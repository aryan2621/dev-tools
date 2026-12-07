use crate::{accounts, db, events};
use lettre::message::header::{self, ContentType};
use lettre::message::{Mailbox, Mailboxes};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub account_id: i64,
    pub to: String,
    pub cc: Option<String>,
    pub subject: String,
    pub text: String,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
}

pub fn queue_send(draft: &Draft, send_at: i64) -> Result<i64, String> {
    if draft.to.trim().is_empty() {
        return Err("Add a recipient".into());
    }
    let payload = serde_json::to_string(draft).map_err(|e| e.to_string())?;
    let c = db::conn();
    c.execute("INSERT INTO outbox (account_id, payload, send_at) VALUES (?, ?, ?)", (draft.account_id, payload, send_at))
        .map_err(|e| e.to_string())?;
    Ok(c.last_insert_rowid())
}

pub fn cancel_send(id: i64) -> Result<bool, String> {
    db::conn()
        .execute("DELETE FROM outbox WHERE id = ? AND claimed = 0", [id])
        .map(|n| n > 0)
        .map_err(|e| e.to_string())
}

async fn send(draft: &Draft) -> Result<(), String> {
    let (acc, pass) = accounts::get(draft.account_id)?;
    let from = Mailbox::new(acc.name.filter(|n| !n.is_empty()), acc.email.parse().map_err(|e| format!("{e}"))?);
    let mut msg = Message::builder()
        .from(from)
        .mailbox(header::To::from(draft.to.parse::<Mailboxes>().map_err(|e| e.to_string())?))
        .subject(draft.subject.clone())
        .header(ContentType::TEXT_PLAIN);
    if let Some(cc) = draft.cc.as_deref().filter(|c| !c.trim().is_empty()) {
        msg = msg.mailbox(header::Cc::from(cc.parse::<Mailboxes>().map_err(|e| e.to_string())?));
    }
    if let Some(r) = &draft.in_reply_to {
        msg = msg.in_reply_to(r.clone());
    }
    if let Some(r) = &draft.references {
        msg = msg.references(r.clone());
    }
    let msg = msg.body(draft.text.clone()).map_err(|e| e.to_string())?;
    AsyncSmtpTransport::<Tokio1Executor>::relay("smtp.gmail.com")
        .map_err(|e| e.to_string())?
        .credentials(Credentials::new(acc.email, pass))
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
    send(&draft).await.map_err(|e| (draft.subject.clone(), e))?;
    Ok(draft)
}

pub fn start() {
    tauri::async_runtime::spawn(async {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        loop {
            tick.tick().await;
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
                        events::toast(format!("Sending \"{subject}\" failed: {msg}"));
                    }
                }
            }
        }
    });
}
