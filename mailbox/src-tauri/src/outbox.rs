use crate::{accounts, db, events};
use lettre::message::header::{self, ContentType};
use base64::Engine;
use lettre::message::{Attachment as Part, Mailbox, Mailboxes, MultiPart, SinglePart};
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
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub calendar: Option<String>,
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

fn body(draft: &Draft) -> Result<MultiPart, String> {
    let text = SinglePart::plain(draft.text.clone());
    let main = match &draft.calendar {
        Some(ics) => MultiPart::alternative().singlepart(text).singlepart(
            SinglePart::builder()
                .header(content_type("text/calendar; method=REPLY; charset=UTF-8")?)
                .body(ics.clone()),
        ),
        None => MultiPart::mixed().singlepart(text),
    };
    let mut out = if draft.calendar.is_some() { MultiPart::mixed().multipart(main) } else { main };
    for a in &draft.attachments {
        let bytes = base64::engine::general_purpose::STANDARD.decode(&a.data_b64).map_err(|e| format!("{}: {e}", a.name))?;
        out = out.singlepart(Part::new(a.name.clone()).body(bytes, content_type(&a.mime).or_else(|_| content_type("application/octet-stream"))?));
    }
    Ok(out)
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

async fn send(draft: &Draft) -> Result<(), String> {
    let (acc, pass) = accounts::get(draft.account_id)?;
    let from = Mailbox::new(acc.name.filter(|n| !n.is_empty()), acc.email.parse().map_err(|e| format!("{e}"))?);
    let mut msg = Message::builder()
        .from(from)
        .mailbox(header::To::from(draft.to.parse::<Mailboxes>().map_err(|e| e.to_string())?))
        .subject(draft.subject.clone());
    if let Some(cc) = draft.cc.as_deref().filter(|c| !c.trim().is_empty()) {
        msg = msg.mailbox(header::Cc::from(cc.parse::<Mailboxes>().map_err(|e| e.to_string())?));
    }
    if let Some(r) = &draft.in_reply_to {
        msg = msg.in_reply_to(r.clone());
    }
    if let Some(r) = &draft.references {
        msg = msg.references(r.clone());
    }
    let msg = if draft.attachments.is_empty() && draft.calendar.is_none() {
        msg.header(ContentType::TEXT_PLAIN).body(draft.text.clone())
    } else {
        msg.multipart(body(draft)?)
    }
    .map_err(|e| e.to_string())?;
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

pub async fn run_due() {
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
        };
        let raw = String::from_utf8(body(&draft).unwrap().formatted()).unwrap();
        assert!(raw.contains("text/calendar; method=REPLY"));
        assert!(raw.contains("filename=\"x.txt\""));
        assert!(raw.contains("hello"));
    }
}
