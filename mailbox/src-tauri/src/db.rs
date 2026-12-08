use rusqlite::{named_params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();

pub fn init(dir: &Path) -> rusqlite::Result<()> {
    std::fs::create_dir_all(dir).ok();
    let conn = Connection::open(dir.join("mail.db"))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    migrate(&conn)?;
    DB.set(Mutex::new(conn)).ok();
    Ok(())
}

pub fn data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default())
        .join("Library/Application Support/com.mailbox.app")
}

const SCHEMA_VERSION: i64 = 4;

fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);")?;
    let version: i64 = conn
        .query_row("SELECT value FROM settings WHERE key = 'schemaVersion'", [], |r| r.get::<_, String>(0))
        .optional()?
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    if version < SCHEMA_VERSION {
        conn.execute_batch("DROP TABLE IF EXISTS messages_fts; DROP TABLE IF EXISTS messages; DROP TABLE IF EXISTS folders; DROP TABLE IF EXISTS labels;")?;
    }
    let restrictive_rules = conn
        .query_row("SELECT sql FROM sqlite_master WHERE name = 'rules'", [], |r| r.get::<_, String>(0))
        .optional()?
        .is_some_and(|sql| sql.contains("CHECK"));
    if restrictive_rules {
        conn.execute_batch("ALTER TABLE rules RENAME TO rules_old;")?;
    }
    conn.execute_batch(include_str!("schema.sql"))?;
    conn.execute_batch(r"UPDATE messages SET labels = REPLACE(labels, '\\\\', '\\') WHERE INSTR(labels, '\\\\') > 0;")?;
    if restrictive_rules {
        conn.execute_batch("INSERT INTO rules SELECT id, field, contains, action FROM rules_old; DROP TABLE rules_old;")?;
    }
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('schemaVersion', ?)",
        [SCHEMA_VERSION.to_string()],
    )?;
    Ok(())
}

pub fn conn() -> MutexGuard<'static, Connection> {
    DB.get().expect("db not initialised").lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Serialize)]
pub struct MessageRow {
    pub id: i64,
    pub account_id: i64,
    pub account_email: String,
    pub uid: i64,
    pub thread_id: String,
    pub message_id: Option<String>,
    pub refs: Option<String>,
    pub subject: String,
    pub from_addr: String,
    pub to_addr: String,
    pub date: i64,
    pub snippet: String,
    pub seen: i64,
    pub flagged: i64,
    pub pinned: i64,
    pub labels: Vec<String>,
    pub snoozed_until: Option<i64>,
    pub remind_at: Option<i64>,
    pub attachments: Vec<AttachmentMeta>,
    pub from_email: Option<String>,
    pub has_attach: i64,
    pub unsub: Option<String>,
    pub unsub_post: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ics: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cnt: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct AttachmentMeta {
    pub name: String,
    pub mime: String,
    pub size: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub undo_seconds: String,
    pub ollama_model: String,
    pub screener: String,
    pub download_all: String,
    pub ai_provider: String,
    pub ai_model: String,
    pub notify: String,
}

impl MessageRow {
    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        let s = |c: &str| r.get::<_, Option<String>>(c).map(Option::unwrap_or_default);
        Ok(Self {
            id: r.get("id")?,
            account_id: r.get("account_id")?,
            account_email: r.get("account_email")?,
            uid: r.get("uid")?,
            thread_id: r.get("thread_id")?,
            message_id: r.get("message_id")?,
            refs: r.get("refs")?,
            subject: s("subject")?,
            from_addr: s("from_addr")?,
            to_addr: s("to_addr")?,
            date: r.get::<_, Option<i64>>("date")?.unwrap_or(0),
            snippet: s("snippet")?,
            seen: r.get("seen")?,
            flagged: r.get("flagged")?,
            pinned: r.get("pinned")?,
            labels: serde_json::from_str(&s("labels")?).unwrap_or_default(),
            snoozed_until: r.get("snoozed_until")?,
            remind_at: r.get("remind_at")?,
            attachments: serde_json::from_str(&s("attachments")?).unwrap_or_default(),
            from_email: r.get("from_email")?,
            has_attach: r.get("has_attach")?,
            unsub: r.get("unsub")?,
            unsub_post: r.get("unsub_post")?,
            ics: r.get("ics").ok().flatten(),
            text: r.get("text").ok().flatten(),
            html: r.get("html").ok().flatten(),
            cnt: r.get("cnt").ok(),
        })
    }
}

const LIST_COLS: &str = "m.id, m.account_id, a.email AS account_email, m.uid, m.thread_id, m.message_id,
  m.refs, m.subject, m.from_addr, m.to_addr, m.date, m.snippet, m.seen, m.flagged, m.pinned, m.labels,
  m.snoozed_until, m.remind_at, m.from_email, m.has_attach, m.attachments, m.unsub, m.unsub_post";

pub const INBOX: &str = "\\Inbox";
pub const SENT: &str = "\\Sent";
pub const DRAFT: &str = "\\Draft";

pub fn has_label(alias: &str, label: &str) -> String {
    format!("EXISTS (SELECT 1 FROM json_each({alias}.labels) WHERE value = '{}')", label.replace('\'', "''"))
}

fn query(sql: &str, params: impl rusqlite::Params) -> Result<Vec<MessageRow>, String> {
    let c = conn();
    let mut stmt = c.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt.query_map(params, MessageRow::from_row).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn get_settings() -> Result<Settings, String> {
    let c = conn();
    let value = |key: &str, default: &str| {
        c.query_row("SELECT value FROM settings WHERE key = ?", [key], |r| r.get(0))
            .optional()
            .map(|v| v.unwrap_or_else(|| default.to_string()))
            .map_err(|e| e.to_string())
    };
    Ok(Settings {
        undo_seconds: value("undoSeconds", "10")?,
        ollama_model: value("ollamaModel", "llama3.1:8b")?,
        screener: value("screener", "0")?,
        download_all: value("downloadAll", "1")?,
        ai_provider: value("aiProvider", "ollama")?,
        ai_model: value("aiModel", "")?,
        notify: value("notify", "1")?,
    })
}

pub fn set_settings(s: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let c = conn();
    for (k, v) in s.iter().filter(|(k, _)| matches!(k.as_str(), "undoSeconds" | "ollamaModel" | "screener" | "downloadAll" | "aiProvider" | "aiModel" | "notify")) {
        let v = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
        c.execute("INSERT OR REPLACE INTO settings (key, value) VALUES (?, ?)", (k, v)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn known() -> String {
    format!(
        "COALESCE(t.from_email IN (SELECT email FROM senders WHERE decision = 'allow')
  OR t.from_email = LOWER(t.account_email)
  OR EXISTS (SELECT 1 FROM messages s WHERE s.account_id = t.account_id AND {}
    AND INSTR(',' || REPLACE(REPLACE(REPLACE(LOWER(s.to_addr), ' ', ','), '<', ','), '>', ',') || ',', ',' || t.from_email || ',') > 0), 0)",
        has_label("s", SENT)
    )
}

const REMINDER_DUE: &str = "m.remind_at IS NOT NULL AND m.remind_at <= :now AND NOT EXISTS (
  SELECT 1 FROM messages n WHERE n.account_id = m.account_id AND n.thread_id = m.thread_id AND n.date > m.date
    AND COALESCE(n.from_email, '') <> LOWER((SELECT email FROM accounts WHERE id = m.account_id)))";

fn view_filter(view: &str) -> String {
    let not_draft = format!("NOT {}", has_label("m", DRAFT));
    let filter = match view {
        "inbox" | "screener" => format!(
            "(({} AND (m.snoozed_until IS NULL OR m.snoozed_until <= :now)) OR ({REMINDER_DUE}))",
            has_label("m", INBOX)
        ),
        "sent" => has_label("m", SENT),
        "drafts" => has_label("m", DRAFT),
        "starred" => format!("m.flagged = 1 AND {not_draft}"),
        "pinned" => format!("m.pinned = 1 AND {not_draft}"),
        "snoozed" => format!("m.snoozed_until > :now AND {not_draft}"),
        "all" => not_draft,
        v => match v.strip_prefix("label:") {
            Some(l) => format!("{} AND {not_draft}", has_label("m", l)),
            None => "0".to_string(),
        },
    };
    format!("({filter}) AND :now IS NOT NULL")
}

fn screen_clauses(view: &str) -> Result<Option<String>, String> {
    let screen = match view {
        "inbox" if get_settings()?.screener == "1" => format!("AND {}", known()),
        "screener" if get_settings()?.screener != "1" => return Ok(None),
        "screener" => format!("AND NOT {}", known()),
        _ => String::new(),
    };
    let blocked = if matches!(view, "inbox" | "screener") {
        "AND COALESCE(t.from_email, '') NOT IN (SELECT email FROM senders WHERE decision = 'block')"
    } else {
        ""
    };
    Ok(Some(format!("{blocked} {screen}")))
}

pub fn list_view(account_id: Option<i64>, view: &str) -> Result<Vec<MessageRow>, String> {
    let Some(screen) = screen_clauses(view)? else { return Ok(vec![]) };
    query(
        &format!(
            "WITH hit AS (SELECT DISTINCT m.account_id, m.thread_id FROM messages m
          WHERE {filter} AND (:acc IS NULL OR m.account_id = :acc))
      SELECT * FROM (
        SELECT {LIST_COLS},
          ROW_NUMBER() OVER (PARTITION BY m.account_id, m.thread_id ORDER BY m.date DESC) AS rn,
          COUNT(*) OVER (PARTITION BY m.account_id, m.thread_id) AS cnt,
          MAX(m.pinned) OVER (PARTITION BY m.account_id, m.thread_id) AS tpin
        FROM messages m JOIN accounts a ON a.id = m.account_id
        JOIN hit h ON h.account_id = m.account_id AND h.thread_id = m.thread_id) t
      WHERE rn = 1 {screen}
      ORDER BY tpin DESC, MAX(date, IFNULL(snoozed_until, 0)) DESC LIMIT 2000",
            filter = view_filter(view)
        ),
        named_params! { ":now": now_ms(), ":acc": account_id },
    )
}

pub fn unread_in_view(account_id: Option<i64>, view: &str) -> Result<Vec<(i64, u32)>, String> {
    let Some(screen) = screen_clauses(view)? else { return Ok(vec![]) };
    let c = conn();
    let mut stmt = c
        .prepare(&format!(
            "SELECT t.account_id, t.uid FROM (
               SELECT m.account_id, m.uid, m.from_email, a.email AS account_email FROM messages m JOIN accounts a ON a.id = m.account_id
               WHERE m.seen = 0 AND {} AND (:acc IS NULL OR m.account_id = :acc)) t
             WHERE 1 {screen}",
            view_filter(view)
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(named_params! { ":now": now_ms(), ":acc": account_id }, |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn mark_seen_uids(account_id: i64, uids: &[u32]) -> Result<(), String> {
    let c = conn();
    for uid in uids {
        c.execute("UPDATE messages SET seen = 1 WHERE account_id = ? AND uid = ?", (account_id, uid)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn list_threads(account_id: Option<i64>) -> Result<Vec<MessageRow>, String> {
    list_view(account_id, "inbox")
}

pub fn screener_threads(account_id: Option<i64>) -> Result<Vec<MessageRow>, String> {
    list_view(account_id, "screener")
}

pub fn labels_list(account_id: Option<i64>) -> Result<Vec<String>, String> {
    let c = conn();
    let mut stmt = c
        .prepare("SELECT DISTINCT name FROM labels WHERE ?1 IS NULL OR account_id = ?1 ORDER BY name COLLATE NOCASE")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([account_id], |r| r.get(0)).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn set_labels_list(account_id: i64, names: &[String]) -> Result<(), String> {
    let c = conn();
    c.execute("DELETE FROM labels WHERE account_id = ?", [account_id]).map_err(|e| e.to_string())?;
    for n in names {
        c.execute("INSERT OR IGNORE INTO labels (account_id, name) VALUES (?, ?)", (account_id, n))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn update_labels(account_id: i64, thread_id: &str, add: &[&str], remove: &[&str]) -> Result<(), String> {
    let c = conn();
    let mut stmt = c
        .prepare("SELECT id, labels FROM messages WHERE account_id = ? AND thread_id = ?")
        .map_err(|e| e.to_string())?;
    let rows: Vec<(i64, String)> = stmt
        .query_map((account_id, thread_id), |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    for (id, raw) in rows {
        let mut labels: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        labels.retain(|l| !remove.contains(&l.as_str()));
        for a in add {
            if !labels.iter().any(|l| l == a) {
                labels.push(a.to_string());
            }
        }
        c.execute(
            "UPDATE messages SET labels = ? WHERE id = ?",
            (serde_json::to_string(&labels).map_err(|e| e.to_string())?, id),
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn set_thread_flag(account_id: i64, thread_id: &str, column: &str, on: bool) -> Result<(), String> {
    let column = match column {
        "flagged" => "flagged",
        "pinned" => "pinned",
        _ => return Err("unknown flag".into()),
    };
    conn()
        .execute(
            &format!("UPDATE messages SET {column} = ? WHERE account_id = ? AND thread_id = ?"),
            (on as i64, account_id, thread_id),
        )
        .map(drop)
        .map_err(|e| e.to_string())
}

pub fn delete_thread(account_id: i64, thread_id: &str) -> Result<(), String> {
    conn()
        .execute("DELETE FROM messages WHERE account_id = ? AND thread_id = ?", (account_id, thread_id))
        .map(drop)
        .map_err(|e| e.to_string())
}

pub fn thread_uids(account_id: i64, thread_id: &str) -> Result<Vec<u32>, String> {
    let c = conn();
    let mut stmt = c
        .prepare("SELECT uid FROM messages WHERE account_id = ? AND thread_id = ?")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map((account_id, thread_id), |r| r.get(0)).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn sender_decision(email: &str) -> Result<Option<String>, String> {
    conn()
        .query_row("SELECT decision FROM senders WHERE email = ?", [email], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())
}

pub fn set_sender(email: &str, decision: &str) -> Result<Vec<(i64, String)>, String> {
    let c = conn();
    c.execute("INSERT OR REPLACE INTO senders (email, decision) VALUES (?, ?)", (email, decision))
        .map_err(|e| e.to_string())?;
    let mut stmt = c
        .prepare(&format!("SELECT DISTINCT account_id, thread_id FROM messages m WHERE {} AND from_email = ?", has_label("m", INBOX)))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([email], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn thread_messages(account_id: i64, thread_id: &str) -> Result<Vec<MessageRow>, String> {
    query(
        &format!(
            "SELECT {LIST_COLS}, m.text, m.html, m.ics FROM messages m JOIN accounts a ON a.id = m.account_id
       WHERE m.account_id = ? AND m.thread_id = ?
       GROUP BY COALESCE(m.message_id, m.id) ORDER BY m.date"
        ),
        (account_id, thread_id),
    )
}

pub fn search_local(q: &str) -> Result<Vec<MessageRow>, String> {
    let fts = to_fts_query(q);
    if fts.is_empty() {
        return Ok(vec![]);
    }
    query(
        &format!(
            "SELECT {LIST_COLS} FROM messages_fts f
       JOIN messages m ON m.id = f.rowid JOIN accounts a ON a.id = m.account_id
       WHERE messages_fts MATCH ? ORDER BY m.date DESC LIMIT 100"
        ),
        [fts],
    )
}

pub fn messages_by_uid(account_id: i64, uids: &[u32]) -> Result<Vec<MessageRow>, String> {
    let mut out = vec![];
    for uid in uids {
        out.extend(query(
            &format!(
                "SELECT {LIST_COLS} FROM messages m JOIN accounts a ON a.id = m.account_id
     WHERE m.account_id = ? AND m.uid = ?"
            ),
            (account_id, uid),
        )?);
    }
    Ok(out)
}

fn get_message_sql() -> String {
    format!("SELECT {LIST_COLS}, m.ics, m.text FROM messages m JOIN accounts a ON a.id = m.account_id WHERE m.id = ?")
}

pub fn get_message(id: i64) -> Result<Option<MessageRow>, String> {
    Ok(query(&get_message_sql(), [id])?.into_iter().next())
}

pub fn mark_seen(id: i64, account_id: i64, message_id: Option<&str>, seen: bool) -> Result<(), String> {
    conn()
        .execute(
            "UPDATE messages SET seen = ? WHERE id = ? OR (account_id = ? AND message_id = ?)",
            (seen as i64, id, account_id, message_id),
        )
        .map(drop)
        .map_err(|e| e.to_string())
}

pub fn inbox_uids(account_id: i64, thread_id: &str) -> Result<Vec<u32>, String> {
    let c = conn();
    let mut stmt = c
        .prepare(&format!("SELECT uid FROM messages m WHERE account_id = ? AND thread_id = ? AND {}", has_label("m", INBOX)))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map((account_id, thread_id), |r| r.get(0)).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn mark_archived(account_id: i64, thread_id: &str) -> Result<(), String> {
    conn()
        .execute("UPDATE messages SET remind_at = NULL WHERE account_id = ? AND thread_id = ?", (account_id, thread_id))
        .map_err(|e| e.to_string())?;
    update_labels(account_id, thread_id, &[], &[INBOX])
}

pub fn add_reminder(account_id: i64, message_id: &str, remind_at: i64) {
    conn()
        .execute("INSERT OR REPLACE INTO reminders (account_id, message_id, remind_at) VALUES (?, ?, ?)", (account_id, message_id, remind_at))
        .ok();
}

pub fn sync_reminders() {
    let c = conn();
    c.execute_batch(
        "UPDATE messages SET remind_at = (SELECT r.remind_at FROM reminders r WHERE r.account_id = messages.account_id AND r.message_id = messages.message_id)
           WHERE EXISTS (SELECT 1 FROM reminders r WHERE r.account_id = messages.account_id AND r.message_id = messages.message_id);
         DELETE FROM reminders WHERE EXISTS (SELECT 1 FROM messages m WHERE m.account_id = reminders.account_id AND m.message_id = reminders.message_id);
         UPDATE messages SET remind_at = NULL WHERE remind_at IS NOT NULL AND EXISTS (
           SELECT 1 FROM messages n WHERE n.account_id = messages.account_id AND n.thread_id = messages.thread_id AND n.date > messages.date
             AND COALESCE(n.from_email, '') <> LOWER((SELECT email FROM accounts WHERE id = messages.account_id)));",
    )
    .ok();
}

pub fn thread_of(account_id: i64, message_id: &str) -> Result<String, String> {
    conn()
        .query_row("SELECT thread_id FROM messages WHERE account_id = ? AND message_id = ? LIMIT 1", (account_id, message_id), |r| r.get(0))
        .map_err(|e| e.to_string())
}

pub fn get_setting(key: &str) -> String {
    conn().query_row("SELECT value FROM settings WHERE key = ?", [key], |r| r.get(0)).unwrap_or_default()
}

pub fn set_setting(key: &str, value: &str) -> Result<(), String> {
    conn().execute("INSERT OR REPLACE INTO settings (key, value) VALUES (?, ?)", (key, value)).map(drop).map_err(|e| e.to_string())
}

pub fn image_sender_allowed(email: &str) -> bool {
    conn().query_row("SELECT 1 FROM image_senders WHERE email = ?", [email.to_lowercase()], |_| Ok(())).is_ok()
}

pub fn image_sender_allow(email: &str) -> Result<(), String> {
    conn().execute("INSERT OR IGNORE INTO image_senders (email) VALUES (?)", [email.to_lowercase()]).map(drop).map_err(|e| e.to_string())
}

pub fn unread_inbox_threads() -> i64 {
    conn()
        .query_row(
            &format!("SELECT COUNT(DISTINCT account_id || thread_id) FROM messages m WHERE seen = 0 AND {}", has_label("m", INBOX)),
            [],
            |r| r.get(0),
        )
        .unwrap_or(0)
}

pub fn snooze(account_id: i64, thread_id: &str, until: Option<i64>) -> Result<(), String> {
    conn()
        .execute(
            "UPDATE messages SET snoozed_until = ? WHERE account_id = ? AND thread_id = ?",
            (until, account_id, thread_id),
        )
        .map(drop)
        .map_err(|e| e.to_string())
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn to_fts_query(input: &str) -> String {
    input
        .split_whitespace()
        .map(|w| w.replace('"', ""))
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts_query_quotes_words_and_strips_quotes() {
        assert_eq!(to_fts_query("  hello \"world\" OR "), "\"hello\"* \"world\"* \"OR\"*");
        assert_eq!(to_fts_query("   "), "");
    }

    #[test]
    fn migrate_resets_mail_cache_but_keeps_accounts() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE accounts (id INTEGER PRIMARY KEY, email TEXT UNIQUE NOT NULL, name TEXT);
             INSERT INTO accounts (email) VALUES ('a@b.c');
             CREATE TABLE messages (id INTEGER PRIMARY KEY, account_id INTEGER, folder TEXT, uid INTEGER, thread_id TEXT);
             INSERT INTO messages (account_id, folder, uid, thread_id) VALUES (1, 'INBOX', 1, 't');",
        )
        .unwrap();
        migrate(&c).unwrap();
        migrate(&c).unwrap();
        let n = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(n("SELECT COUNT(*) FROM accounts"), 1);
        assert_eq!(n("SELECT COUNT(*) FROM messages"), 0);
        assert_eq!(n("SELECT COUNT(*) FROM pragma_table_info('messages') WHERE name = 'labels'"), 1);
    }

    #[test]
    fn views_filter_by_label() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c).unwrap();
        c.execute_batch(
            r#"INSERT INTO accounts (id, email) VALUES (1, 'me@x.com');
             INSERT INTO messages (account_id, uid, thread_id, date, labels) VALUES
               (1, 1, 'a', 1, '["\\Inbox","Work"]'), (1, 2, 'a', 2, '["\\Sent"]'),
               (1, 3, 'b', 3, '["Work"]'), (1, 4, 'c', 4, '["\\Draft"]');"#,
        )
        .unwrap();
        let count = |v: &str| {
            c.query_row(
                &format!("SELECT COUNT(DISTINCT thread_id) FROM messages m WHERE {}", view_filter(v).replace(":now", "0")),
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
        };
        assert_eq!(count("inbox"), 1);
        for v in ["inbox", "sent", "drafts", "starred", "pinned", "snoozed", "all", "label:Work"] {
            assert!(view_filter(v).contains(":now"), "{v}");
        }
        assert_eq!(count("sent"), 1);
        assert_eq!(count("label:Work"), 2);
        assert_eq!(count("all"), 2);
        assert_eq!(count("drafts"), 1);
    }

    #[test]
    fn snoozed_and_label_views_exclude_drafts() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c).unwrap();
        c.execute_batch(
            r#"INSERT INTO accounts (id, email) VALUES (1, 'me@x.com');
             INSERT INTO messages (account_id, uid, thread_id, date, labels, snoozed_until) VALUES
               (1, 1, 'a', 1, '["Work"]', 500), (1, 2, 'b', 2, '["Work","\\Draft"]', 500);"#,
        )
        .unwrap();
        for v in ["snoozed", "label:Work"] {
            let n: i64 = c
                .query_row(&format!("SELECT COUNT(*) FROM messages m WHERE {}", view_filter(v).replace(":now", "0")), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 1, "{v}");
        }
    }

    #[test]
    fn known_matches_whole_addresses_only() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c).unwrap();
        c.execute_batch(
            r#"INSERT INTO accounts (id, email) VALUES (1, 'me@x.com');
             INSERT INTO messages (account_id, uid, thread_id, labels, to_addr) VALUES
               (1, 1, 'a', '["\\Sent"]', 'Jim Bob <jimbob@x.com>, Amy <amy@x.com>');"#,
        )
        .unwrap();
        let is_known = |email: &str| {
            c.query_row(
                &format!("SELECT {} FROM (SELECT 1 AS account_id, ?1 AS from_email, 'me@x.com' AS account_email) t", known()),
                [email],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
        };
        assert_eq!(is_known("jimbob@x.com"), 1);
        assert_eq!(is_known("amy@x.com"), 1);
        assert_eq!(is_known("bob@x.com"), 0);
    }

    #[test]
    fn get_message_selects_text() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c).unwrap();
        c.execute_batch(
            "INSERT INTO accounts (id, email) VALUES (1, 'me@x.com');
             INSERT INTO messages (id, account_id, uid, thread_id, text) VALUES (7, 1, 1, 'a', 'invoice body');",
        )
        .unwrap();
        let row = c.query_row(&get_message_sql(), [7], MessageRow::from_row).unwrap();
        assert_eq!(row.text.as_deref(), Some("invoice body"));
    }

    #[test]
    fn inbox_includes_due_reminder_until_reply() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c).unwrap();
        c.execute_batch(
            r#"INSERT INTO accounts (id, email) VALUES (1, 'me@x.com');
             INSERT INTO messages (account_id, uid, thread_id, date, labels, from_email, remind_at) VALUES
               (1, 1, 'a', 10, '["\\Sent"]', 'me@x.com', 50),
               (1, 2, 'b', 10, '["\\Sent"]', 'me@x.com', 500),
               (1, 3, 'c', 10, '["\\Sent"]', 'me@x.com', 50),
               (1, 4, 'c', 20, '["\\Inbox"]', 'you@x.com', NULL);"#,
        )
        .unwrap();
        let n: i64 = c
            .query_row(
                &format!("SELECT COUNT(DISTINCT thread_id) FROM messages m WHERE thread_id <> 'c' AND {}", view_filter("inbox").replace(":now", "100")),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
        let c_threads: i64 = c
            .query_row(
                &format!("SELECT COUNT(*) FROM messages m WHERE thread_id = 'c' AND {REMINDER_DUE}").replace(":now", "100"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(c_threads, 0);
    }
}

#[cfg(test)]
pub fn blank_message() -> MessageRow {
    MessageRow {
        id: 0,
        account_id: 0,
        account_email: String::new(),
        uid: 0,
        thread_id: String::new(),
        message_id: None,
        refs: None,
        subject: String::new(),
        from_addr: String::new(),
        to_addr: String::new(),
        date: 0,
        snippet: String::new(),
        seen: 0,
        flagged: 0,
        pinned: 0,
        labels: vec![],
        remind_at: None,
        attachments: vec![],
        snoozed_until: None,
        from_email: None,
        has_attach: 0,
        unsub: None,
        unsub_post: 0,
        ics: None,
        text: None,
        html: None,
        cnt: None,
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;

    #[test]
    fn migrate_relaxes_restrictive_rules_table_keeping_rows() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE rules (id INTEGER PRIMARY KEY, field TEXT NOT NULL CHECK (field IN ('from', 'subject')), contains TEXT NOT NULL, action TEXT NOT NULL CHECK (action IN ('archive', 'read')));
             INSERT INTO rules (field, contains, action) VALUES ('from', 'news', 'archive');",
        )
        .unwrap();
        migrate(&conn).unwrap();
        conn.execute("INSERT INTO rules (field, contains, action) VALUES ('has_attachment', '', 'label:x')", []).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM rules", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
        migrate(&conn).unwrap();
    }
}
