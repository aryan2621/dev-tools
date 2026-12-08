use crate::db::Settings;
use crate::{accounts, events};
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

type Parser = fn(&str) -> Result<Option<String>, String>;

const CLAUDE_URL: &str = "https://api.anthropic.com/v1/messages";
const CLAUDE_VERSION: &str = "2026-10-21";
const OPENAI_URL: &str = "https://api.openai.com/v1/chat/completions";
const OLLAMA_URL: &str = "http://localhost:11434/api/chat";

fn key_name(provider: &str) -> Result<String, String> {
    match provider {
        "claude" | "openai" => Ok(format!("{provider}-api-key")),
        _ => Err(format!("Unknown AI provider: {provider}")),
    }
}

pub fn key_set(provider: &str, key: &str) -> Result<(), String> {
    let entry = accounts::entry(&key_name(provider)?)?;
    if key.is_empty() {
        entry.delete_credential().ok();
        return Ok(());
    }
    entry.set_password(key).map_err(|e| e.to_string())
}

pub fn key_status(provider: &str) -> Result<bool, String> {
    Ok(accounts::entry(&key_name(provider)?)?.get_password().is_ok())
}

fn api_key(provider: &str) -> Result<String, String> {
    accounts::entry(&key_name(provider)?)?
        .get_password()
        .map_err(|_| format!("No {provider} API key. Add it in Settings > AI."))
}

fn model_for(s: &Settings) -> String {
    let chosen = s.ai_model.trim();
    match s.ai_provider.as_str() {
        "claude" if chosen.is_empty() => "claude-opus-5-5".into(),
        "openai" if chosen.is_empty() => "gpt-4o-mini".into(),
        "claude" | "openai" => chosen.into(),
        _ => s.ollama_model.clone(),
    }
}

fn chat_messages(system: &str, thread: &str) -> Value {
    json!([{ "role": "system", "content": system }, { "role": "user", "content": thread }])
}

fn request(s: &Settings, system: &str, thread: String) -> Result<(reqwest::RequestBuilder, Parser), String> {
    let client = reqwest::Client::new();
    let model = model_for(s);
    Ok(match s.ai_provider.as_str() {
        "claude" => (
            client
                .post(CLAUDE_URL)
                .header("x-api-key", api_key("claude")?)
                .header("anthropic-version", CLAUDE_VERSION)
                .json(&json!({
                    "model": model, "max_tokens": 2048, "stream": true, "system": system,
                    "messages": [{ "role": "user", "content": thread }]
                })),
            parse_claude,
        ),
        "openai" => (
            client
                .post(OPENAI_URL)
                .bearer_auth(api_key("openai")?)
                .json(&json!({ "model": model, "stream": true, "messages": chat_messages(system, &thread) })),
            parse_openai,
        ),
        _ => (
            client.post(OLLAMA_URL).json(&json!({ "model": model, "stream": true, "messages": chat_messages(system, &thread) })),
            parse_ollama,
        ),
    })
}

fn http_error(status: reqwest::StatusCode, body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    v["error"]["message"]
        .as_str()
        .or(v["error"].as_str())
        .map(str::to_string)
        .unwrap_or_else(|| if body.is_empty() { status.to_string() } else { body.to_string() })
}

pub async fn run(req_id: &str, kind: &str, me: &str, thread: String, settings: &Settings) -> Result<(), String> {
    let ollama = !matches!(settings.ai_provider.as_str(), "claude" | "openai");
    let (req, parse) = request(settings, &system_prompt(kind, me)?, thread)?;
    let res = req.send().await.map_err(|e| {
        if ollama && e.is_connect() {
            "Ollama is not running. Start it with `ollama serve` or open the Ollama app.".to_string()
        } else {
            e.to_string()
        }
    })?;
    let status = res.status();
    if ollama && status == reqwest::StatusCode::NOT_FOUND {
        let model = model_for(settings);
        return Err(format!("Model \"{model}\" not found. Run: ollama pull {model}"));
    }
    if !status.is_success() {
        return Err(http_error(status, &res.text().await.unwrap_or_default()));
    }
    let mut stream = res.bytes_stream();
    let mut buf: Vec<u8> = vec![];
    while let Some(bytes) = stream.next().await {
        buf.extend(bytes.map_err(|e| e.to_string())?);
        while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            emit_line(req_id, parse, &line)?;
        }
    }
    emit_line(req_id, parse, &buf)
}

fn emit_line(req_id: &str, parse: Parser, line: &[u8]) -> Result<(), String> {
    if let Some(text) = parse(String::from_utf8_lossy(line).trim())?.filter(|t| !t.is_empty()) {
        events::emit("ai:chunk", Chunk { req_id: req_id.into(), text });
    }
    Ok(())
}

fn parse_json(line: &str) -> Result<Option<Value>, String> {
    if line.is_empty() {
        return Ok(None);
    }
    serde_json::from_str(line).map(Some).map_err(|e| e.to_string())
}

fn sse_data(line: &str) -> Option<&str> {
    line.strip_prefix("data:").map(str::trim).filter(|d| *d != "[DONE]")
}

fn parse_ollama(line: &str) -> Result<Option<String>, String> {
    let Some(v) = parse_json(line)? else { return Ok(None) };
    match v["error"].as_str() {
        Some(err) => Err(err.to_string()),
        None => Ok(v["message"]["content"].as_str().map(str::to_string)),
    }
}

fn parse_openai(line: &str) -> Result<Option<String>, String> {
    let Some(v) = sse_data(line).map(parse_json).transpose()?.flatten() else { return Ok(None) };
    match v["error"]["message"].as_str() {
        Some(err) => Err(err.to_string()),
        None => Ok(v["choices"][0]["delta"]["content"].as_str().map(str::to_string)),
    }
}

fn parse_claude(line: &str) -> Result<Option<String>, String> {
    let Some(v) = sse_data(line).map(parse_json).transpose()?.flatten() else { return Ok(None) };
    match v["type"].as_str() {
        Some("error") => Err(v["error"]["message"].as_str().unwrap_or("Claude API error").to_string()),
        Some("content_block_delta") if v["delta"]["type"] == "text_delta" => Ok(v["delta"]["text"].as_str().map(str::to_string)),
        _ => Ok(None),
    }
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
        MessageRow { subject: "s".into(), from_addr: format!("u{i}"), text: Some("x".repeat(10)), ..crate::db::blank_message() }
    }

    #[test]
    fn thread_to_prompt_keeps_newest_messages_and_trims_bodies() {
        let msgs: Vec<_> = (1..=3).map(row).collect();
        let out = thread_to_prompt(&msgs, 2, 5);
        assert!(!out.contains("u1") && out.contains("u2") && out.contains("u3"));
        assert!(!out.contains(&"x".repeat(6)));
        assert!(out.contains("1970-01-01T00:00:00.000Z"));
    }

    #[test]
    fn parses_claude_sse_lines() {
        let delta = r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}}"#;
        assert_eq!(parse_claude(delta).unwrap().as_deref(), Some("Hi"));
        assert_eq!(parse_claude("event: content_block_delta").unwrap(), None);
        assert_eq!(parse_claude(r#"data: {"type":"message_stop"}"#).unwrap(), None);
        let err = r#"data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
        assert_eq!(parse_claude(err).unwrap_err(), "Overloaded");
    }

    #[test]
    fn parses_openai_sse_lines() {
        let delta = r#"data: {"choices":[{"delta":{"content":"Yo"}}]}"#;
        assert_eq!(parse_openai(delta).unwrap().as_deref(), Some("Yo"));
        assert_eq!(parse_openai("data: [DONE]").unwrap(), None);
        assert_eq!(parse_openai(r#"data: {"choices":[{"delta":{"role":"assistant"}}]}"#).unwrap(), None);
        assert_eq!(parse_openai("").unwrap(), None);
        assert_eq!(parse_openai(r#"data: {"error":{"message":"bad key"}}"#).unwrap_err(), "bad key");
    }

    #[test]
    fn parses_ollama_lines_and_http_errors() {
        assert_eq!(parse_ollama(r#"{"message":{"content":"a"}}"#).unwrap().as_deref(), Some("a"));
        assert_eq!(parse_ollama(r#"{"error":"boom"}"#).unwrap_err(), "boom");
        assert_eq!(http_error(reqwest::StatusCode::UNAUTHORIZED, r#"{"error":{"message":"invalid x-api-key"}}"#), "invalid x-api-key");
    }
}
