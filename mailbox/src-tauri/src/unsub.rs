use crate::{db, outbox};
use serde_json::{json, Value};

#[derive(Default, Debug, PartialEq)]
pub struct Targets {
    pub url: Option<String>,
    pub mailto: Option<String>,
}

pub fn parse(header: &str) -> Targets {
    let mut t = Targets::default();
    for part in header.split('<').skip(1).filter_map(|p| p.split('>').next()) {
        let part = part.trim();
        let lower = part.to_lowercase();
        if lower.starts_with("mailto:") && t.mailto.is_none() {
            t.mailto = Some(part.to_string());
        } else if (lower.starts_with("https://") || lower.starts_with("http://")) && t.url.is_none() {
            t.url = Some(part.to_string());
        }
    }
    t
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn mailto_parts(mailto: &str) -> (String, String) {
    let rest = &mailto[7..];
    let (to, query) = rest.split_once('?').unwrap_or((rest, ""));
    let subject = query
        .split('&')
        .find_map(|kv| kv.split_once('=').filter(|(k, _)| k.eq_ignore_ascii_case("subject")))
        .map_or_else(|| "unsubscribe".to_string(), |(_, v)| decode(v));
    (decode(to), subject)
}

pub async fn run(id: i64) -> Result<Value, String> {
    let m = db::get_message(id)?.ok_or("Message not found")?;
    let t = parse(m.unsub.as_deref().ok_or("No unsubscribe option")?);
    if let Some(url) = t.url.as_ref().filter(|u| m.unsub_post != 0 && u.to_lowercase().starts_with("https://")) {
        reqwest::Client::new()
            .post(url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body("List-Unsubscribe=One-Click")
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.to_string())?;
        return Ok(json!("done"));
    }
    if let Some(mailto) = t.mailto {
        let (to, subject) = mailto_parts(&mailto);
        let draft = outbox::Draft {
            account_id: m.account_id,
            to,
            cc: None,
            subject,
            text: String::new(),
            in_reply_to: None,
            references: None,
            attachments: vec![],
            calendar: None,
            ..Default::default()
        };
        outbox::queue_send(&draft, db::now_ms())?;
        return Ok(json!("done"));
    }
    t.url.map(|url| json!({ "open": url })).ok_or_else(|| "No usable unsubscribe link".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_header_targets() {
        let t = parse("<mailto:u@x.com?subject=Stop%20me>, <https://x.com/u?id=1>");
        assert_eq!(t.url.as_deref(), Some("https://x.com/u?id=1"));
        assert_eq!(mailto_parts(&t.mailto.unwrap()), ("u@x.com".into(), "Stop me".into()));
        assert_eq!(parse("<mailto:a@b.c>").url, None);
        assert_eq!(mailto_parts("mailto:a@b.c").1, "unsubscribe");
        assert_eq!(parse("junk"), Targets::default());
    }
}
