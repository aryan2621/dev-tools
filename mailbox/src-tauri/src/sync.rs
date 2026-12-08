use crate::db::AttachmentMeta;
use crate::{db, events, notify, rules};
use async_imap::types::{Fetch, Flag, Name, NameAttribute};
use async_imap::{Client, Session};
use async_native_tls::TlsStream;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use base64::Engine;
use futures::TryStreamExt;
use mail_parser::{Address, HeaderValue, Message, MessageParser, MessagePart, MimeHeaders};
use rusqlite::{params, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::async_runtime::{spawn, JoinHandle};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

const HOST: &str = "imap.gmail.com";
const SYNC_DAYS: u64 = 90;
const RESYNC: Duration = Duration::from_secs(300);
const BATCH: usize = 500;
const OLDER: usize = 50;
const BACKFILL: usize = 200;
const DEFAULT_ALL: &str = "[Gmail]/All Mail";
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

type Sess = Session<TlsStream<TcpStream>>;
type R<T> = Result<T, String>;

struct Account {
    email: String,
    pass: String,
    task: JoinHandle<()>,
    synced: bool,
}

struct Paths {
    all: String,
    trash: Option<String>,
    spam: Option<String>,
    drafts: Option<String>,
    labels: Vec<String>,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Trash,
    Spam,
}

static ACCOUNTS: OnceLock<Mutex<HashMap<i64, Account>>> = OnceLock::new();

fn accounts() -> std::sync::MutexGuard<'static, HashMap<i64, Account>> {
    ACCOUNTS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn err(e: impl ToString) -> String {
    e.to_string()
}

fn creds(account_id: i64) -> R<(String, String)> {
    if let Some(a) = accounts().get(&account_id) {
        return Ok((a.email.clone(), a.pass.clone()));
    }
    crate::accounts::get(account_id).map(|(a, pass)| (a.email, pass))
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn imap_date(ms: u64) -> String {
    let z = (ms / 86_400_000) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{day:02}-{}-{year}", MONTHS[month as usize - 1])
}

const UTF7: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_encode_padding(false)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

fn utf7_encode(s: &str) -> String {
    fn flush(run: &mut Vec<u16>, out: &mut String) {
        if !run.is_empty() {
            let bytes: Vec<u8> = run.iter().flat_map(|u| u.to_be_bytes()).collect();
            out.push_str(&format!("&{}-", UTF7.encode(bytes).replace('/', ",")));
            run.clear();
        }
    }
    let (mut out, mut run) = (String::new(), Vec::new());
    for c in s.chars() {
        if (' '..='~').contains(&c) {
            flush(&mut run, &mut out);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            run.extend(c.encode_utf16(&mut [0; 2]).iter());
        }
    }
    flush(&mut run, &mut out);
    out
}

fn utf7_decode(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let Some(end) = tail.find('-') else { break };
        let chunk = &tail[..end];
        let decoded = if chunk.is_empty() {
            Some("&".to_string())
        } else {
            UTF7.decode(chunk.replace(',', "/")).ok().map(|b| {
                String::from_utf16_lossy(&b.chunks_exact(2).map(|p| u16::from_be_bytes([p[0], p[1]])).collect::<Vec<_>>())
            })
        };
        out.push_str(&decoded.unwrap_or_else(|| rest[i..i + end + 2].to_string()));
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn gmraw_query(q: &str) -> String {
    let clean = q.replace(['\r', '\n'], " ").replace('\\', "\\\\").replace('"', "\\\"");
    let charset = if clean.is_ascii() { "" } else { "CHARSET UTF-8 " };
    format!("{charset}X-GM-RAW \"{clean}\"")
}

fn thread_id(refs: &[String], reply_to: &[String], message_id: Option<&str>, uid: u32) -> String {
    refs.first()
        .or(reply_to.first())
        .map(String::as_str)
        .or(message_id)
        .map_or_else(|| format!("uid:{uid}"), String::from)
}

fn ids(v: &HeaderValue) -> Vec<String> {
    match v {
        HeaderValue::TextList(l) => l.iter().map(|s| s.to_string()).collect(),
        HeaderValue::Text(s) => vec![s.to_string()],
        _ => vec![],
    }
}

fn addr_text(a: Option<&Address>) -> String {
    a.map(|a| {
        a.iter()
            .filter_map(|x| match (x.name(), x.address()) {
                (Some(n), Some(e)) => Some(format!("{n} <{e}>")),
                (None, Some(e)) => Some(e.to_string()),
                (Some(n), None) => Some(n.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(", ")
    })
    .unwrap_or_default()
}

fn invite_ics(m: &Message) -> Option<String> {
    m.parts
        .iter()
        .filter(|p| p.content_type().is_some_and(|c| c.ctype().eq_ignore_ascii_case("text") && c.subtype().is_some_and(|s| s.eq_ignore_ascii_case("calendar"))))
        .filter_map(|p| p.text_contents())
        .find(|t| t.contains("METHOD:REQUEST"))
        .map(str::to_string)
}

fn imap_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' { chars.next().unwrap_or(c) } else { c });
    }
    out
}

fn fetch_labels(f: &Fetch) -> String {
    let labels: Vec<String> = f.gmail_labels().map(|l| l.iter().map(|x| utf7_decode(&imap_unescape(x))).collect()).unwrap_or_default();
    serde_json::to_string(&labels).unwrap_or_else(|_| "[]".into())
}

fn attachment_name(a: &MessagePart) -> String {
    a.attachment_name().unwrap_or("attachment").to_string()
}

fn attachment_mime(a: &MessagePart) -> String {
    a.content_type()
        .map(|c| format!("{}/{}", c.ctype(), c.subtype().unwrap_or("octet-stream")))
        .unwrap_or_else(|| "application/octet-stream".into())
}

fn attachments(m: &Message) -> String {
    let list: Vec<AttachmentMeta> = m
        .attachments()
        .map(|a| AttachmentMeta { name: attachment_name(a), mime: attachment_mime(a), size: a.contents().len() })
        .collect();
    serde_json::to_string(&list).unwrap_or_else(|_| "[]".into())
}

fn ingest(account_id: i64, f: &Fetch, gm_thrid: Option<&str>) -> R<Option<i64>> {
    let (Some(uid), Some(raw)) = (f.uid, f.body()) else { return Ok(None) };
    let Some(m) = MessageParser::default().parse(raw) else { return Ok(None) };
    let text = m.body_text(0).map(|t| t.into_owned()).unwrap_or_default();
    let html = if m.html_body.is_empty() { None } else { m.body_html(0).map(|h| h.into_owned()) };
    let refs = ids(m.references());
    let thread = gm_thrid.map_or_else(|| thread_id(&refs, &ids(m.in_reply_to()), m.message_id(), uid), |t| format!("gm:{t}"));
    let date = m.date().map_or(now_ms() as i64, |d| d.to_timestamp() * 1000);
    let snippet: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    let seen = f.flags().any(|x| matches!(x, Flag::Seen));
    let flagged = f.flags().any(|x| matches!(x, Flag::Flagged));
    let from_email = m.from().and_then(|a| a.first()).and_then(|a| a.address()).map(str::to_lowercase);
    let unsub = m.header_raw("List-Unsubscribe").map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "));
    let unsub_post = m.header_raw("List-Unsubscribe-Post").is_some_and(|v| v.contains("One-Click"));
    let c = db::conn();
    let n = c
        .execute(
            "INSERT OR IGNORE INTO messages
             (account_id, uid, thread_id, message_id, refs, subject, from_addr, to_addr, date, snippet, text, html, seen,
              from_email, unsub, unsub_post, ics, has_attach, gm_thrid, flagged, labels, attachments)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                account_id,
                uid,
                thread,
                m.message_id(),
                (!refs.is_empty()).then(|| refs.join(" ")),
                m.subject().unwrap_or("(no subject)"),
                addr_text(m.from()),
                addr_text(m.to()),
                date,
                snippet,
                text,
                html,
                seen,
                from_email,
                unsub,
                unsub_post,
                invite_ics(&m),
                m.attachment_count() > 0,
                gm_thrid,
                flagged,
                fetch_labels(f),
                attachments(&m)
            ],
        )
        .map_err(err)?;
    Ok((n > 0).then(|| c.last_insert_rowid()))
}

const FETCH_BODY: &str = "(UID FLAGS X-GM-LABELS BODY.PEEK[])";

async fn fetch_into(s: &mut Sess, account_id: i64, folder: &str, set: &str, after: u32) -> R<(Vec<i64>, u32)> {
    let (email, pass) = creds(account_id)?;
    let thrids = thrid_map(&email, &pass, folder, set).await.unwrap_or_else(|e| {
        eprintln!("thrid_map failed: {e}");
        HashMap::new()
    });
    let mut stream = s.uid_fetch(set, FETCH_BODY).await.map_err(err)?;
    let (mut added, mut max) = (Vec::new(), after);
    while let Some(f) = stream.try_next().await.map_err(err)? {
        let Some(uid) = f.uid.filter(|u| *u > after) else { continue };
        added.extend(ingest(account_id, &f, thrids.get(&uid).map(String::as_str))?);
        max = max.max(uid);
    }
    Ok((added, max))
}

async fn tls_stream() -> R<TlsStream<TcpStream>> {
    let tcp = TcpStream::connect((HOST, 993)).await.map_err(err)?;
    async_native_tls::connect(HOST, tcp).await.map_err(err)
}

fn imap_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn parse_thrids(raw: &str) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    for line in raw.lines().filter(|l| l.starts_with("* ") && l.contains("FETCH")) {
        let mut uid = None;
        let mut thrid = None;
        let mut w = line.split(|c: char| c.is_whitespace() || c == '(' || c == ')');
        while let Some(k) = w.next() {
            match k {
                "UID" => uid = w.next().and_then(|v| v.parse::<u32>().ok()),
                "X-GM-THRID" => thrid = w.next().filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())),
                _ => {}
            }
        }
        if let (Some(u), Some(t)) = (uid, thrid) {
            out.insert(u, t.to_string());
        }
    }
    out
}

async fn thrid_map(email: &str, pass: &str, folder: &str, uid_set: &str) -> R<HashMap<u32, String>> {
    let (rd, mut wr) = tokio::io::split(tls_stream().await?);
    let mut rd = BufReader::new(rd);
    let mut greeting = String::new();
    rd.read_line(&mut greeting).await.map_err(err)?;
    let cmds = [
        format!("LOGIN {} {}", imap_quote(email), imap_quote(pass)),
        format!("SELECT {}", imap_quote(folder)),
        format!("UID FETCH {uid_set} (UID X-GM-THRID)"),
        "LOGOUT".to_string(),
    ];
    let mut text = String::new();
    for (i, cmd) in cmds.iter().enumerate() {
        let tag = format!("t{i}");
        wr.write_all(format!("{tag} {cmd}\r\n").as_bytes()).await.map_err(err)?;
        loop {
            let mut line = String::new();
            if rd.read_line(&mut line).await.map_err(err)? == 0 {
                return Err("connection closed".into());
            }
            if let Some(status) = line.strip_prefix(&format!("{tag} ")) {
                if !status.starts_with("OK") && i < 3 {
                    return Err(format!("{cmd}: {}", status.trim()).replace(pass, "***"));
                }
                break;
            }
            text.push_str(&line);
        }
    }
    Ok(parse_thrids(&text))
}

async fn connect(email: &str, pass: &str) -> R<Sess> {
    Client::new(tls_stream().await?).login(email, pass).await.map_err(|(e, _)| {
        format!("Gmail rejected the login ({e}). Use a Gmail app password and make sure IMAP is enabled in Gmail settings.")
    })
}

fn special(names: &[Name], wanted: fn(&NameAttribute) -> bool) -> Option<String> {
    names
        .iter()
        .find(|n| n.attributes().iter().any(wanted))
        .map(|n| n.name().to_string())
}

fn is_user_label(n: &Name) -> bool {
    let name = n.name();
    name != "INBOX"
        && !name.starts_with("[Gmail]")
        && !name.starts_with("[Google Mail]")
        && !n.attributes().iter().any(|a| matches!(a, NameAttribute::NoSelect))
}

async fn find_paths(s: &mut Sess) -> R<Paths> {
    let names: Vec<Name> = s
        .list(Some(""), Some("*"))
        .await
        .map_err(err)?
        .try_collect()
        .await
        .map_err(err)?;
    Ok(Paths {
        all: special(&names, |a| matches!(a, NameAttribute::All)).unwrap_or_else(|| DEFAULT_ALL.to_string()),
        trash: special(&names, |a| matches!(a, NameAttribute::Trash)),
        spam: special(&names, |a| matches!(a, NameAttribute::Junk)),
        drafts: special(&names, |a| matches!(a, NameAttribute::Drafts)),
        labels: names.iter().filter(|n| is_user_label(n)).map(|n| utf7_decode(n.name())).collect(),
    })
}

fn uid_set(uids: &[u32]) -> String {
    uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

fn uid_chunks(uids: &[u32]) -> impl Iterator<Item = String> + '_ {
    uids.chunks(BATCH).map(uid_set)
}

async fn refresh(s: &mut Sess, account_id: i64, last: u32, modseq: u64) -> R<bool> {
    let mut stream = s
        .uid_fetch(format!("1:{last}"), format!("(UID FLAGS X-GM-LABELS) (CHANGEDSINCE {modseq})"))
        .await
        .map_err(err)?;
    let mut changed = false;
    while let Some(f) = stream.try_next().await.map_err(err)? {
        let Some(uid) = f.uid else { continue };
        let seen = f.flags().any(|x| matches!(x, Flag::Seen));
        let flagged = f.flags().any(|x| matches!(x, Flag::Flagged));
        changed |= db::conn()
            .execute(
                "UPDATE messages SET seen = ?, flagged = ?, labels = ? WHERE account_id = ? AND uid = ?",
                params![seen, flagged, fetch_labels(&f), account_id, uid],
            )
            .map_err(err)?
            > 0;
    }
    Ok(changed)
}

async fn prune(s: &mut Sess, account_id: i64) -> R<bool> {
    let local = {
        let c = db::conn();
        let mut stmt = c
            .prepare("SELECT uid FROM messages WHERE account_id = ?")
            .map_err(err)?;
        let rows = stmt.query_map([account_id], |r| r.get::<_, u32>(0)).map_err(err)?;
        rows.collect::<Result<Vec<u32>, _>>().map_err(err)?
    };
    if local.is_empty() {
        return Ok(false);
    }
    let mut found = HashSet::new();
    for set in uid_chunks(&local) {
        found.extend(s.uid_search(format!("UID {set}")).await.map_err(err)?);
    }
    let gone: Vec<u32> = local.into_iter().filter(|u| !found.contains(u)).collect();
    let c = db::conn();
    for uid in &gone {
        c.execute("DELETE FROM messages WHERE account_id = ? AND uid = ?", params![account_id, uid]).map_err(err)?;
    }
    Ok(!gone.is_empty())
}

async fn sync_mail(s: &mut Sess, account_id: i64, path: &str) -> R<(Vec<i64>, bool)> {
    let mbox = s.select_condstore(path).await.map_err(err)?;
    let validity = mbox.uid_validity.unwrap_or(0).to_string();
    let prev: Option<(String, u32, Option<u64>)> = db::conn()
        .query_row(
            "SELECT uid_validity, last_uid, modseq FROM folders WHERE account_id = ? AND path = ?",
            params![account_id, path],
            |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, Option<i64>>(2)?.map(|v| v as u64))),
        )
        .optional()
        .map_err(err)?;
    let (last, modseq) = match prev {
        Some((v, last, ms)) if v == validity => (last, ms),
        Some(_) => {
            db::conn().execute("DELETE FROM messages WHERE account_id = ?", [account_id]).map_err(err)?;
            db::set_setting(&backfill_key(account_id), "")?;
            (0, None)
        }
        None => (0, None),
    };
    let (mut added, mut max) = (Vec::new(), last);
    if mbox.exists > 0 {
        let sets = if last > 0 {
            if mbox.uid_next.is_some_and(|n| n <= last + 1) { vec![] } else { vec![format!("{}:*", last + 1)] }
        } else {
            let since = imap_date(now_ms() - SYNC_DAYS * 86_400_000);
            let mut uids: Vec<u32> = s.uid_search(format!("SINCE {since}")).await.map_err(err)?.into_iter().collect();
            uids.sort_unstable_by(|a, b| b.cmp(a));
            uid_chunks(&uids).collect()
        };
        for set in sets {
            let (a, m) = fetch_into(s, account_id, path, &set, last).await?;
            added.extend(a);
            max = max.max(m);
        }
    }
    let mut changed = false;
    if let (Some(ms), true) = (modseq, last > 0) {
        changed |= refresh(s, account_id, last, ms).await?;
    }
    changed |= prune(s, account_id).await?;
    db::conn()
        .execute(
            "INSERT OR REPLACE INTO folders (account_id, path, uid_validity, last_uid, modseq) VALUES (?, ?, ?, ?, ?)",
            params![account_id, path, validity, max, mbox.highest_modseq.map(|v| v as i64)],
        )
        .map_err(err)?;
    Ok((added, changed))
}

async fn sync_all(s: &mut Sess, account_id: i64, paths: &Paths) -> R<()> {
    let (added, changed) = sync_mail(s, account_id, &paths.all).await?;
    db::sync_reminders();
    if changed || !added.is_empty() {
        events::mail_changed();
    }
    rules::apply(&added).await;
    if accounts().get(&account_id).is_some_and(|a| a.synced) {
        notify::new_mail(&added);
    }
    Ok(())
}

fn backfill_key(account_id: i64) -> String {
    format!("backfill:{account_id}")
}

async fn older(s: &mut Sess, account_id: i64, folder: &str, n: usize) -> R<usize> {
    let floor = match db::get_setting(&backfill_key(account_id)).parse::<u32>() {
        Ok(f) => Some(f),
        Err(_) => db::conn()
            .query_row("SELECT MIN(uid) FROM messages WHERE account_id = ?", [account_id], |r| r.get(0))
            .map_err(err)?,
    };
    let query = match floor {
        Some(1) => return Ok(0),
        Some(m) => format!("UID 1:{}", m - 1),
        None => "ALL".to_string(),
    };
    let mut uids: Vec<u32> = s.uid_search(query).await.map_err(err)?.into_iter().collect();
    uids.sort_unstable();
    uids.drain(..uids.len().saturating_sub(n));
    if uids.is_empty() {
        return Ok(0);
    }
    let added = fetch_into(s, account_id, folder, &uid_set(&uids), 0).await?.0.len();
    db::set_setting(&backfill_key(account_id), &uids[0].to_string())?;
    Ok(added)
}

fn mark_synced(account_id: i64) {
    if let Some(a) = accounts().get_mut(&account_id) {
        if !a.synced {
            a.synced = true;
            events::mail_changed();
        }
    }
}

async fn session(account_id: i64, email: &str, pass: &str, attempt: &mut u32) -> R<()> {
    let mut s = connect(email, pass).await?;
    let paths = find_paths(&mut s).await?;
    db::set_labels_list(account_id, &paths.labels)?;
    sync_all(&mut s, account_id, &paths).await?;
    *attempt = 0;
    mark_synced(account_id);
    events::mail_changed();
    let mut backfill = true;
    loop {
        if backfill && db::get_settings()?.download_all == "1" {
            backfill = older(&mut s, account_id, &paths.all, BACKFILL).await? > 0;
            if backfill {
                events::mail_changed();
            }
        }
        let wait = if backfill && db::get_settings()?.download_all == "1" { Duration::from_secs(1) } else { RESYNC };
        let mut idle = s.idle();
        idle.init().await.map_err(err)?;
        {
            let (fut, _stop) = idle.wait_with_timeout(wait);
            fut.await.map_err(err)?;
        }
        s = idle.done().await.map_err(err)?;
        sync_all(&mut s, account_id, &paths).await?;
    }
}

async fn run(account_id: i64, email: String, pass: String) {
    let mut attempt = 0u32;
    loop {
        if let Err(e) = session(account_id, &email, &pass, &mut attempt).await {
            eprintln!("sync {email}: {e}");
            mark_synced(account_id);
        }
        let delay = (2u64 << attempt.min(5)).min(60);
        attempt += 1;
        tokio::time::sleep(Duration::from_secs(delay)).await;
    }
}

pub async fn probe(email: &str, pass: &str) -> Result<(), String> {
    connect(email, pass).await?.logout().await.map_err(err)
}

pub fn start(account_id: i64, email: String, pass: String) {
    stop(account_id);
    let task = spawn(run(account_id, email.clone(), pass.clone()));
    accounts().insert(account_id, Account { email, pass, task, synced: false });
}

pub fn syncing() -> Vec<i64> {
    accounts().iter().filter(|(_, a)| !a.synced).map(|(id, _)| *id).collect()
}

pub fn stop(account_id: i64) {
    if let Some(a) = accounts().remove(&account_id) {
        a.task.abort();
    }
}

async fn open_all(account_id: i64) -> R<(Sess, Paths)> {
    let (email, pass) = creds(account_id)?;
    let mut s = connect(&email, &pass).await?;
    let paths = find_paths(&mut s).await?;
    s.select(&paths.all).await.map_err(err)?;
    Ok((s, paths))
}

pub async fn store(account_id: i64, uids: &[u32], op: &str) -> Result<(), String> {
    if uids.is_empty() {
        return Ok(());
    }
    let (mut s, _) = open_all(account_id).await?;
    for set in uid_chunks(uids) {
        s.uid_store(set, op).await.map_err(err)?.try_collect::<Vec<_>>().await.map_err(err)?;
    }
    s.logout().await.ok();
    Ok(())
}

pub fn label_op(add: bool, label: &str) -> String {
    let atom = if label.starts_with('\\') { label.to_string() } else { imap_quote(&utf7_encode(label)) };
    format!("{}X-GM-LABELS ({atom})", if add { '+' } else { '-' })
}

pub async fn set_seen(account_id: i64, uid: u32, seen: bool) -> Result<(), String> {
    store(account_id, &[uid], if seen { "+FLAGS (\\Seen)" } else { "-FLAGS (\\Seen)" }).await
}

pub async fn set_flagged(account_id: i64, uids: &[u32], on: bool) -> Result<(), String> {
    store(account_id, uids, if on { "+FLAGS (\\Flagged)" } else { "-FLAGS (\\Flagged)" }).await
}

pub async fn archive(account_id: i64, uids: Vec<u32>) -> Result<(), String> {
    store(account_id, &uids, &label_op(false, db::INBOX)).await
}

pub async fn set_label(account_id: i64, uids: &[u32], label: &str, add: bool) -> Result<(), String> {
    store(account_id, uids, &label_op(add, label)).await
}

pub async fn move_to(account_id: i64, uids: &[u32], target: Target) -> Result<(), String> {
    if uids.is_empty() {
        return Ok(());
    }
    let (mut s, paths) = open_all(account_id).await?;
    let dest = match target {
        Target::Trash => paths.trash,
        Target::Spam => paths.spam,
    }
    .ok_or("Gmail folder not found")?;
    for set in uid_chunks(uids) {
        s.uid_mv(set, &dest).await.map_err(err)?;
    }
    s.logout().await.ok();
    Ok(())
}

pub async fn open_draft(account_id: i64, uid: u32) -> R<crate::outbox::Draft> {
    let raw = fetch_raw(account_id, uid).await?;
    let m = MessageParser::default().parse(&raw).ok_or("Unreadable draft")?;
    let reply = ids(m.in_reply_to()).into_iter().next();
    let refs = ids(m.references());
    let attachments = m
        .attachments()
        .map(|a| crate::outbox::Attachment {
            name: attachment_name(a),
            mime: attachment_mime(a),
            data_b64: base64::engine::general_purpose::STANDARD.encode(a.contents()),
        })
        .collect();
    Ok(crate::outbox::Draft {
        account_id,
        to: addr_text(m.to()),
        cc: Some(addr_text(m.cc())).filter(|c| !c.is_empty()),
        subject: m.subject().unwrap_or_default().to_string(),
        text: m.body_text(0).unwrap_or_default().to_string(),
        references: Some(refs.join(" ")).filter(|r| !r.is_empty()).or_else(|| reply.clone()),
        in_reply_to: reply,
        attachments,
        draft_message_id: m.message_id().map(str::to_string),
        ..Default::default()
    })
}

async fn expunge_draft(s: &mut Sess, account_id: i64, drafts: &str, message_id: &str) -> R<()> {
    s.select(drafts).await.map_err(err)?;
    let uids: Vec<u32> = s
        .uid_search(format!("HEADER Message-ID {}", imap_quote(&format!("<{message_id}>"))))
        .await
        .map_err(err)?
        .into_iter()
        .collect();
    if !uids.is_empty() {
        s.uid_store(uid_set(&uids), "+FLAGS (\\Deleted)").await.map_err(err)?.try_collect::<Vec<_>>().await.map_err(err)?;
        s.uid_expunge(uid_set(&uids)).await.map_err(err)?.try_collect::<Vec<_>>().await.map_err(err)?;
    }
    db::conn()
        .execute(
            "DELETE FROM messages WHERE account_id = ? AND message_id = ? AND EXISTS (SELECT 1 FROM json_each(labels) WHERE value = '\\Draft')",
            params![account_id, message_id],
        )
        .map_err(err)?;
    Ok(())
}

pub async fn save_draft(account_id: i64, raw: Vec<u8>, replaces: Option<&str>) -> R<()> {
    let (mut s, paths) = open_all(account_id).await?;
    let drafts = paths.drafts.ok_or("No Drafts folder")?;
    if let Some(id) = replaces {
        expunge_draft(&mut s, account_id, &drafts, id).await?;
    }
    s.append(&drafts, Some("(\\Draft)"), None, raw).await.map_err(err)?;
    s.logout().await.ok();
    events::mail_changed();
    Ok(())
}

pub async fn delete_draft(account_id: i64, message_id: &str) -> R<()> {
    let (mut s, paths) = open_all(account_id).await?;
    let drafts = paths.drafts.ok_or("No Drafts folder")?;
    expunge_draft(&mut s, account_id, &drafts, message_id).await?;
    s.logout().await.ok();
    events::mail_changed();
    Ok(())
}

pub async fn fetch_raw(account_id: i64, uid: u32) -> Result<Vec<u8>, String> {
    let (mut s, _) = open_all(account_id).await?;
    let raw = {
        let mut stream = s.uid_fetch(uid.to_string(), "(UID BODY.PEEK[])").await.map_err(err)?;
        let mut raw = None;
        while let Some(f) = stream.try_next().await.map_err(err)? {
            if f.uid == Some(uid) {
                raw = f.body().map(<[u8]>::to_vec);
            }
        }
        raw
    };
    s.logout().await.ok();
    raw.ok_or_else(|| "Message not found on Gmail".to_string())
}

pub async fn load_older(account_id: Option<i64>) -> Result<usize, String> {
    let ids: Vec<i64> = accounts().keys().copied().filter(|id| account_id.map_or(true, |a| a == *id)).collect();
    let (mut added, mut failed, mut last_err) = (0, 0, String::new());
    for id in &ids {
        let result: R<usize> = async {
            let (mut s, paths) = open_all(*id).await?;
            let n = older(&mut s, *id, &paths.all, OLDER).await?;
            s.logout().await.ok();
            Ok(n)
        }
        .await;
        match result {
            Ok(n) => added += n,
            Err(e) => {
                eprintln!("load older {id}: {e}");
                failed += 1;
                last_err = e;
            }
        }
    }
    if failed > 0 && failed == ids.len() {
        return Err(last_err);
    }
    if added > 0 {
        events::mail_changed();
    }
    Ok(added)
}

pub struct Found {
    pub account_id: i64,
    pub uids: Vec<u32>,
}

async fn search_account(account_id: i64, q: &str, limit: usize) -> R<Found> {
    let (mut s, paths) = open_all(account_id).await?;
    let folder = paths.all;
    let mut uids: Vec<u32> = s.uid_search(gmraw_query(q)).await.map_err(err)?.into_iter().collect();
    uids.sort_unstable();
    uids.drain(..uids.len().saturating_sub(limit));
    if !uids.is_empty() {
        fetch_into(&mut s, account_id, &folder, &uid_set(&uids), 0).await?;
    }
    s.logout().await.ok();
    Ok(Found { account_id, uids })
}

pub async fn server_search(q: &str, limit: usize) -> Result<Vec<Found>, String> {
    let ids: Vec<i64> = accounts().keys().copied().collect();
    let (mut out, mut failed, mut last_err) = (Vec::new(), 0, String::new());
    for id in &ids {
        match search_account(*id, q, limit).await {
            Ok(f) if !f.uids.is_empty() => out.push(f),
            Ok(_) => {}
            Err(e) => {
                eprintln!("server search: {e}");
                failed += 1;
                last_err = e;
            }
        }
    }
    if failed > 0 && failed == ids.len() {
        return Err(format!("Gmail search failed: {last_err}"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn threading_fallback_order() {
        assert_eq!(thread_id(&v(&["a", "b"]), &v(&["c"]), Some("d"), 1), "a");
        assert_eq!(thread_id(&[], &v(&["c"]), Some("d"), 1), "c");
        assert_eq!(thread_id(&[], &[], Some("d"), 1), "d");
        assert_eq!(thread_id(&[], &[], None, 7), "uid:7");
    }

    #[test]
    fn parses_thrids() {
        let raw = "* OK hi\r\n* 12 FETCH (X-GM-THRID 1803921334456445623 UID 4521)\r\n* 13 FETCH (UID 4522 X-GM-THRID 99)\r\n* 14 FETCH (UID 5)\r\njunk\r\n";
        let m = parse_thrids(raw);
        assert_eq!(m.len(), 2);
        assert_eq!(m[&4521], "1803921334456445623");
        assert_eq!(m[&4522], "99");
        assert_eq!(imap_quote("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }

    #[test]
    fn imap_date_formats() {
        assert_eq!(imap_date(0), "01-Jan-1970");
        assert_eq!(imap_date(1_709_164_800_000), "29-Feb-2024");
    }

    #[test]
    fn gmraw_escapes() {
        assert_eq!(gmraw_query("a\"b\\c\nd"), "X-GM-RAW \"a\\\"b\\\\c d\"");
    }

    #[test]
    fn utf7_round_trips() {
        for s in ["Café", "日本語", "A&B", "plain", "x/y é & 😀"] {
            assert_eq!(utf7_decode(&utf7_encode(s)), s);
        }
        assert_eq!(utf7_encode("A&B"), "A&-B");
        assert_eq!(utf7_encode("Café"), "Caf&AOk-");
        assert_eq!(utf7_decode("&ZeVnLIqe-"), "日本語");
        assert_eq!(imap_unescape(r#"\\Inbox"#), r"\Inbox");
        assert_eq!(imap_unescape(r#"a\"b"#), r#"a"b"#);
        assert_eq!(utf7_decode("bad&!!-x"), "bad&!!-x");
    }

    #[test]
    fn non_ascii_search_declares_charset() {
        assert_eq!(gmraw_query("café"), "CHARSET UTF-8 X-GM-RAW \"café\"");
    }

    #[test]
    fn uid_lists_are_chunked() {
        let uids: Vec<u32> = (1..=1001).collect();
        assert_eq!(uid_chunks(&uids).count(), 3);
        assert_eq!(uid_chunks(&uids[..2]).collect::<Vec<_>>(), vec!["1,2"]);
    }

    #[test]
    fn label_ops() {
        assert_eq!(label_op(true, "Café"), "+X-GM-LABELS (\"Caf&AOk-\")");
        assert_eq!(label_op(false, "\\Inbox"), "-X-GM-LABELS (\\Inbox)");
        assert_eq!(label_op(true, "My \"x\""), "+X-GM-LABELS (\"My \\\"x\\\"\")");
    }
}
