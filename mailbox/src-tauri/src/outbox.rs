use crate::{accounts, db, events};
use lettre::message::header::{self, ContentType};
use base64::Engine;
use lettre::address::Envelope;
use lettre::message::{Attachment as Part, Mailbox, Mailboxes, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub account_id: i64,
    pub to: String,
    pub cc: Option<String>,
    pub subject: String,
    pub text: String,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub calendar: Option<String>,
    #[serde(default)]
    pub draft_message_id: Option<String>,
    #[serde(default)]
    pub remind_days: Option<i64>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub name: String,
    pub mime: String,
    pub data_b64: String,
}

fn content_type(v: &str) -> Result<ContentType, String> {
    ContentType::parse(v).map_err(|e| e.to_string())
}

pub fn markdown_html(text: &str) -> String {
    use pulldown_cmark::{html::push_html, Event, Parser};
    let mut out = String::new();
    push_html(
        &mut out,
        Parser::new(text).map(|e| match e {
            Event::Html(t) | Event::InlineHtml(t) => Event::Text(t),
            Event::SoftBreak => Event::HardBreak,
            e => e,
        }),
    );
    out
}

fn body(draft: &Draft) -> Result<MultiPart, String> {
    let mut main = MultiPart::alternative().singlepart(SinglePart::plain(draft.text.clone())).singlepart(SinglePart::html(markdown_html(&draft.text)));
    if let Some(ics) = &draft.calendar {
        main = main.singlepart(SinglePart::builder().header(content_type("text/calendar; method=REPLY; charset=UTF-8")?).body(ics.clone()));
    }
    if draft.attachments.is_empty() {
        return Ok(main);
    }
    let mut out = MultiPart::mixed().multipart(main);
    for a in &draft.attachments {
        let bytes = base64::engine::general_purpose::STANDARD.decode(&a.data_b64).map_err(|e| format!("{}: {e}", a.name))?;
        out = out.singlepart(Part::new(a.name.clone()).body(bytes, content_type(&a.mime).or_else(|_| content_type("application/octet-stream"))?));
    }
    Ok(out)
}

static COUNTER: AtomicU32 = AtomicU32::new(0);

pub fn new_message_id() -> String {
    format!("{}.{}@mailbox", db::now_ms(), COUNTER.fetch_add(1, Ordering::Relaxed))
}

fn bracket_ids(ids: &str) -> String {
    ids.split_whitespace().map(|i| format!("<{}>", i.trim_matches(['<', '>']))).collect::<Vec<_>>().join(" ")
}

pub fn build_message(draft: &Draft, from: Mailbox, message_id: &str, as_draft: bool) -> Result<Message, String> {
    let mut msg = Message::builder().from(from.clone()).subject(draft.subject.clone()).message_id(Some(format!("<{message_id}>")));
    match draft.to.parse::<Mailboxes>() {
        Ok(to) if !draft.to.trim().is_empty() => msg = msg.mailbox(header::To::from(to)),
        Err(e) if !as_draft => return Err(e.to_string()),
        _ if as_draft => msg = msg.envelope(Envelope::new(Some(from.email.clone()), vec![from.email.clone()]).map_err(|e| e.to_string())?),
        _ => return Err("Add a recipient".into()),
    }
    if let Some(cc) = draft.cc.as_deref().filter(|c| !c.trim().is_empty()) {
        match cc.parse::<Mailboxes>() {
            Ok(cc) => msg = msg.mailbox(header::Cc::from(cc)),
            Err(e) if !as_draft => return Err(e.to_string()),
            _ => {}
        }
    }
    if let Some(r) = draft.in_reply_to.as_deref().map(bracket_ids).filter(|r| !r.is_empty()) {
        msg = msg.in_reply_to(r);
    }
    if let Some(r) = draft.references.as_deref().map(bracket_ids).filter(|r| !r.is_empty()) {
        msg = msg.references(r);
    }
    msg.multipart(body(draft)?).map_err(|e| e.to_string())
}

pub fn from_mailbox(account_id: i64) -> Result<(Mailbox, String, String), String> {
    let (acc, pass) = accounts::get(account_id)?;
    let from = Mailbox::new(acc.name.filter(|n| !n.is_empty()), acc.email.parse().map_err(|e| format!("{e}"))?);
    Ok((from, acc.email, pass))
}

pub fn queue_send(draft: &Draft, send_at: i64) -> Result<i64, String> {
    if draft.to.trim().is_empty() {
        return Err("Add a recipient".into());
    }
    let payload = serde_json::to_string(draft).map_err(|e| e.to_string())?;
    let c = db::conn();
    c.execute("INSERT INTO outbox (account_id, payload, send_at) VALUES (?, ?, ?)", (draft.account_id, payload, send_at))
        .map_err(|e| e.to_string())?;
    let id = c.last_insert_rowid();
    drop(c);
    events::mail_changed();
    Ok(id)
}

pub fn cancel_send(id: i64) -> Result<bool, String> {
    db::conn()
        .execute("DELETE FROM outbox WHERE id = ? AND (claimed = 0 OR error IS NOT NULL)", [id])
        .map(|n| n > 0)
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    id: i64,
    account_id: i64,
    to: String,
    subject: String,
    send_at: i64,
    error: Option<String>,
}

pub fn list_pending() -> Result<Vec<Pending>, String> {
    let c = db::conn();
    let mut stmt = c
        .prepare("SELECT id, payload, send_at, error FROM outbox WHERE claimed = 0 OR error IS NOT NULL ORDER BY send_at")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?)))
        .map_err(|e| e.to_string())?;
    Ok(rows
        .flatten()
        .filter_map(|(id, payload, send_at, error)| {
            let d: Draft = serde_json::from_str(&payload).ok()?;
            Some(Pending { id, account_id: d.account_id, to: d.to, subject: d.subject, send_at, error })
        })
        .collect())
}

async fn send(draft: &Draft, message_id: &str) -> Result<(), String> {
    let (from, email, pass) = from_mailbox(draft.account_id)?;
    let msg = build_message(draft, from, message_id, false)?;
    AsyncSmtpTransport::<Tokio1Executor>::relay("smtp.gmail.com")
        .map_err(|e| e.to_string())?
        .credentials(Credentials::new(email, pass))
        .build()
        .send(msg)
        .await
        .map(drop)
        .map_err(|e| e.to_string())
}

fn due() -> Vec<(i64, String)> {
    let c = db::conn();
    let Ok(mut stmt) = c.prepare("SELECT id, payload FROM outbox WHERE claimed = 0 AND send_at <= ?") else {
        return vec![];
    };
    stmt.query_map([db::now_ms()], |r| Ok((r.get(0)?, r.get(1)?)))
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
}

fn claim(id: i64) -> bool {
    db::conn().execute("UPDATE outbox SET claimed = 1 WHERE id = ? AND claimed = 0", [id]).is_ok_and(|n| n > 0)
}

async fn deliver(payload: &str) -> Result<Draft, (String, String)> {
    let draft: Draft = serde_json::from_str(payload).map_err(|e| (String::new(), e.to_string()))?;
    let message_id = new_message_id();
    send(&draft, &message_id).await.map_err(|e| (draft.subject.clone(), e))?;
    if let Some(days) = draft.remind_days {
        db::add_reminder(draft.account_id, &message_id, db::now_ms() + days * 86_400_000);
    }
    if let Some(id) = &draft.draft_message_id {
        crate::sync::delete_draft(draft.account_id, id).await.ok();
    }
    Ok(draft)
}

const INTERRUPTED_AFTER_MS: i64 = 600_000;

fn mark_interrupted(c: &rusqlite::Connection, now: i64) -> rusqlite::Result<usize> {
    c.execute(
        "UPDATE outbox SET error = 'Interrupted, may not have sent' WHERE claimed = 1 AND error IS NULL AND send_at < ?",
        [now - INTERRUPTED_AFTER_MS],
    )
}

pub async fn run_due() {
    if mark_interrupted(&db::conn(), db::now_ms()).is_ok_and(|n| n > 0) {
        events::mail_changed();
    }
    for (id, payload) in due() {
        if !claim(id) {
            continue;
        }
        match deliver(&payload).await {
            Ok(_) => {
                db::conn().execute("DELETE FROM outbox WHERE id = ?", [id]).ok();
                events::mail_changed();
            }
            Err((subject, msg)) => {
                db::conn().execute("UPDATE outbox SET error = ? WHERE id = ?", (&msg, id)).ok();
                eprintln!("send {id}: {msg}");
                events::toast(format!("Sending \"{subject}\" failed: {msg}"));
            }
        }
    }
}

pub fn start() {
    tauri::async_runtime::spawn(async {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        loop {
            tick.tick().await;
            run_due().await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_includes_calendar_reply_and_attachment() {
        let draft = Draft {
            account_id: 1,
            to: "a@b.c".into(),
            cc: None,
            subject: "s".into(),
            text: "hi".into(),
            in_reply_to: None,
            references: None,
            attachments: vec![Attachment { name: "x.txt".into(), mime: "text/plain".into(), data_b64: "aGVsbG8=".into() }],
            calendar: Some("BEGIN:VCALENDAR".into()),
            ..Default::default()
        };
        let raw = String::from_utf8(body(&draft).unwrap().formatted()).unwrap();
        assert!(raw.contains("text/calendar; method=REPLY"));
        assert!(raw.contains("filename=\"x.txt\""));
        assert!(raw.contains("hello"));
    }

    #[test]
    fn markdown_escapes_html_and_keeps_breaks() {
        let html = markdown_html("**hi**\nthere <b>x</b>");
        assert!(html.contains("<strong>hi</strong>"));
        assert!(html.contains("<br />"));
        assert!(html.contains("&lt;b&gt;"));
    }

    #[test]
    fn draft_without_recipient_builds() {
        let from = Mailbox::new(None, "me@x.com".parse().unwrap());
        let d = Draft { subject: "s".into(), text: "hi".into(), ..Default::default() };
        let raw = String::from_utf8(build_message(&d, from.clone(), "id@mailbox", true).unwrap().formatted()).unwrap();
        assert!(raw.contains("Message-ID: <id@mailbox>"));
        assert!(raw.contains("text/html"));
        assert!(build_message(&d, from, "id@mailbox", false).is_err());
    }

    #[test]
    fn references_get_angle_brackets() {
        let from = Mailbox::new(None, "me@x.com".parse().unwrap());
        let d = Draft {
            to: "a@b.c".into(),
            in_reply_to: Some("one@x".into()),
            references: Some("one@x <two@x>  three@x".into()),
            ..Default::default()
        };
        let raw = String::from_utf8(build_message(&d, from, "id@mailbox", false).unwrap().formatted()).unwrap();
        assert!(raw.contains("In-Reply-To: <one@x>"));
        assert!(raw.contains("References: <one@x> <two@x> <three@x>"));
    }

    #[test]
    fn stale_claimed_rows_become_errors() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("schema.sql")).unwrap();
        c.execute_batch(
            "INSERT INTO outbox (account_id, payload, send_at, claimed) VALUES (1, '{}', 0, 1), (1, '{}', 2000000, 1), (1, '{}', 0, 0);",
        )
        .unwrap();
        assert_eq!(mark_interrupted(&c, 2_000_000).unwrap(), 1);
        let n: i64 = c.query_row("SELECT COUNT(*) FROM outbox WHERE error IS NOT NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }
}
