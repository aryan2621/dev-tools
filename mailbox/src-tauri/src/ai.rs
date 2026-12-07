use crate::events;
use futures::StreamExt;
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Chunk {
    req_id: String,
    text: String,
}

fn system_prompt(kind: &str, me: &str) -> Result<String, String> {
    match kind {
        "summary" => Ok("Summarize this email thread in 3-5 short bullet points. Lead with what is being asked of the reader and any deadlines. Plain text only.".into()),
        "reply" => Ok(format!("You are drafting a reply as {me} to the latest message in this email thread. Write only the reply body in plain text: no subject line, no placeholders like [Name]. Keep it short and match the thread's tone.")),
        _ => Err(format!("Unknown AI kind: {kind}")),
    }
}

pub async fn run(req_id: &str, kind: &str, me: &str, thread: String, model: &str) -> Result<(), String> {
    let body = json!({
        "model": model,
        "stream": true,
        "messages": [
            { "role": "system", "content": system_prompt(kind, me)? },
            { "role": "user", "content": thread }
        ]
    });
    let res = reqwest::Client::new()
        .post("http://localhost:11434/api/chat")
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            if e.is_connect() {
                "Ollama is not running. Start it with `ollama serve` or open the Ollama app.".to_string()
            } else {
                e.to_string()
            }
        })?;
    let status = res.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(format!("Model \"{model}\" not found. Run: ollama pull {model}"));
    }
    if !status.is_success() {
        return Err(res.text().await.unwrap_or_else(|_| status.to_string()));
    }
    let mut stream = res.bytes_stream();
    let mut buf: Vec<u8> = vec![];
    while let Some(bytes) = stream.next().await {
        buf.extend(bytes.map_err(|e| e.to_string())?);
        while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            emit_line(req_id, &line)?;
        }
    }
    emit_line(req_id, &buf)
}

fn emit_line(req_id: &str, line: &[u8]) -> Result<(), String> {
    if line.iter().all(u8::is_ascii_whitespace) {
        return Ok(());
    }
    let v: Value = serde_json::from_slice(line).map_err(|e| e.to_string())?;
    if let Some(err) = v["error"].as_str() {
        return Err(err.to_string());
    }
    if let Some(text) = v["message"]["content"].as_str().filter(|t| !t.is_empty()) {
        events::emit("ai:chunk", Chunk { req_id: req_id.into(), text: text.into() });
    }
    Ok(())
}

fn iso(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000
    )
}

pub fn thread_to_prompt(msgs: &[crate::db::MessageRow], max_msgs: usize, max_chars: usize) -> String {
    msgs[msgs.len().saturating_sub(max_msgs)..]
        .iter()
        .map(|m| {
            let text: String = m.text.as_deref().unwrap_or("").chars().take(max_chars).collect();
            format!("From: {}\nDate: {}\nSubject: {}\n\n{}", m.from_addr, iso(m.date), m.subject, text)
        })
        .collect::<Vec<_>>()
        .join("\n\n---\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::MessageRow;

    fn row(i: usize) -> MessageRow {
        MessageRow {
            id: 0,
            account_id: 0,
            account_email: String::new(),
            uid: 0,
            thread_id: String::new(),
            message_id: None,
            refs: None,
            subject: "s".into(),
            from_addr: format!("u{i}"),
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
            text: Some("x".repeat(10)),
            html: None,
            cnt: None,
        }
    }

    #[test]
    fn thread_to_prompt_keeps_newest_messages_and_trims_bodies() {
        let msgs: Vec<_> = (1..=3).map(row).collect();
        let out = thread_to_prompt(&msgs, 2, 5);
        assert!(!out.contains("u1") && out.contains("u2") && out.contains("u3"));
        assert!(!out.contains(&"x".repeat(6)));
        assert!(out.contains("1970-01-01T00:00:00.000Z"));
    }
}
