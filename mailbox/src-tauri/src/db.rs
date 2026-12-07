use rusqlite::{named_params, Connection, OptionalExtension, Row};
use serde::Serialize;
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

const SCHEMA_VERSION: i64 = 3;

fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);")?;
    let version: i64 = conn
        .query_row("SELECT value FROM settings WHERE key = 'schemaVersion'", [], |r| r.get::<_, String>(0))
        .optional()?
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    if version < SCHEMA_VERSION {
        conn.execute_batch("DROP TABLE IF EXISTS messages_fts; DROP TABLE IF EXISTS messages; DROP TABLE IF EXISTS folders;")?;
    }
    conn.execute_batch(include_str!("schema.sql"))?;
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
    pub folder: String,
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
    pub snoozed_until: Option<i64>,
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub undo_seconds: String,
    pub ollama_model: String,
    pub screener: String,
}

impl MessageRow {
    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        let s = |c: &str| r.get::<_, Option<String>>(c).map(Option::unwrap_or_default);
        Ok(Self {
            id: r.get("id")?,
            account_id: r.get("account_id")?,
            account_email: r.get("account_email")?,
            folder: r.get("folder")?,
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
            snoozed_until: r.get("snoozed_until")?,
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

const LIST_COLS: &str = "m.id, m.account_id, a.email AS account_email, m.folder, m.uid, m.thread_id, m.message_id,
  m.refs, m.subject, m.from_addr, m.to_addr, m.date, m.snippet, m.seen, m.snoozed_until,
  m.from_email, m.has_attach, m.unsub, m.unsub_post";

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
    })
}

pub fn set_settings(s: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let c = conn();
    for (k, v) in s.iter().filter(|(k, _)| matches!(k.as_str(), "undoSeconds" | "ollamaModel" | "screener")) {
        let v = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
        c.execute("INSERT OR REPLACE INTO settings (key, value) VALUES (?, ?)", (k, v)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

const KNOWN: &str = "COALESCE(t.from_email IN (SELECT email FROM senders WHERE decision = 'allow')
  OR t.from_email = LOWER(t.account_email)
  OR EXISTS (SELECT 1 FROM messages s WHERE s.account_id = t.account_id AND s.folder <> 'INBOX'
    AND INSTR(LOWER(s.to_addr), t.from_email) > 0), 0)";

fn inbox_threads(account_id: Option<i64>, screen: &str) -> Result<Vec<MessageRow>, String> {
    query(
        &format!(
            "SELECT * FROM (
        SELECT {LIST_COLS},
          ROW_NUMBER() OVER (PARTITION BY m.account_id, m.thread_id ORDER BY m.date DESC) AS rn,
          COUNT(*) OVER (PARTITION BY m.account_id, m.thread_id) AS cnt
        FROM messages m JOIN accounts a ON a.id = m.account_id
        WHERE m.folder = 'INBOX' AND m.archived = 0
          AND (m.snoozed_until IS NULL OR m.snoozed_until <= :now)
          AND (:acc IS NULL OR m.account_id = :acc)) t
      WHERE rn = 1 AND COALESCE(t.from_email, '') NOT IN (SELECT email FROM senders WHERE decision = 'block') {screen}
      ORDER BY MAX(date, IFNULL(snoozed_until, 0)) DESC LIMIT 2000"
        ),
        named_params! { ":now": now_ms(), ":acc": account_id },
    )
}

pub fn list_threads(account_id: Option<i64>) -> Result<Vec<MessageRow>, String> {
    let screen = if get_settings()?.screener == "1" { format!("AND {KNOWN}") } else { String::new() };
    inbox_threads(account_id, &screen)
}

pub fn screener_threads(account_id: Option<i64>) -> Result<Vec<MessageRow>, String> {
    if get_settings()?.screener != "1" {
        return Ok(vec![]);
    }
    inbox_threads(account_id, &format!("AND NOT {KNOWN}"))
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
        .prepare("SELECT DISTINCT account_id, thread_id FROM messages WHERE folder = 'INBOX' AND archived = 0 AND from_email = ?")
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

pub fn messages_by_uid(account_id: i64, folder: &str, uids: &[u32]) -> Result<Vec<MessageRow>, String> {
    let mut out = vec![];
    for uid in uids {
        out.extend(query(
            &format!(
                "SELECT {LIST_COLS} FROM messages m JOIN accounts a ON a.id = m.account_id
     WHERE m.account_id = ? AND m.folder = ? AND m.uid = ?"
            ),
            (account_id, folder, uid),
        )?);
    }
    Ok(out)
}

pub fn get_message(id: i64) -> Result<Option<MessageRow>, String> {
    Ok(query(
        &format!("SELECT {LIST_COLS}, m.ics FROM messages m JOIN accounts a ON a.id = m.account_id WHERE m.id = ?"),
        [id],
    )?
    .into_iter()
    .next())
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
        .prepare("SELECT uid FROM messages WHERE account_id = ? AND thread_id = ? AND folder = 'INBOX'")
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map((account_id, thread_id), |r| r.get(0)).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn mark_archived(account_id: i64, thread_id: &str) -> Result<(), String> {
    conn()
        .execute(
            "UPDATE messages SET archived = 1 WHERE account_id = ? AND thread_id = ? AND folder = 'INBOX'",
            (account_id, thread_id),
        )
        .map(drop)
        .map_err(|e| e.to_string())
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
        assert_eq!(n("SELECT COUNT(*) FROM pragma_table_info('messages') WHERE name = 'from_email'"), 1);
    }
}
