use crate::db::{self, MessageRow};
use crate::{commands, sync};
use serde::Serialize;

#[derive(Serialize)]
pub struct Rule {
    id: i64,
    field: String,
    contains: String,
    action: String,
}

const FIELDS: [&str; 6] = ["from", "subject", "text", "has_attachment", "list", "label"];

fn matches(rule: &Rule, m: &MessageRow) -> bool {
    let needle = rule.contains.to_lowercase();
    let has = |s: &str| s.to_lowercase().contains(&needle);
    match rule.field.as_str() {
        "from" => has(&m.from_addr),
        "subject" => has(&m.subject),
        "text" => has(m.text.as_deref().unwrap_or("")),
        "has_attachment" => m.has_attach != 0,
        "list" => m.unsub.is_some() && has(&m.from_addr),
        "label" => m.labels.iter().any(|l| l.eq_ignore_ascii_case(&rule.contains)),
        _ => false,
    }
}

fn valid_action(action: &str) -> bool {
    match action.split_once(':') {
        Some(("label", name)) => !name.trim().is_empty(),
        Some(("snooze", hours)) => hours.parse::<u32>().is_ok_and(|h| h > 0),
        _ => matches!(action, "archive" | "read" | "star" | "trash" | "spam"),
    }
}

pub fn list() -> Result<Vec<Rule>, String> {
    let c = db::conn();
    let mut stmt = c.prepare("SELECT id, field, contains, action FROM rules ORDER BY id").map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok(Rule { id: r.get(0)?, field: r.get(1)?, contains: r.get(2)?, action: r.get(3)? }))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn add(field: &str, contains: &str, action: &str) -> Result<(), String> {
    if !FIELDS.contains(&field) {
        return Err(format!("Unknown rule field: {field}"));
    }
    if !valid_action(action) {
        return Err(format!("Unknown rule action: {action}"));
    }
    if contains.trim().is_empty() && !matches!(field, "has_attachment" | "list") {
        return Err("Enter text to match".into());
    }
    db::conn()
        .execute("INSERT INTO rules (field, contains, action) VALUES (?, ?, ?)", (field, contains.trim(), action))
        .map(drop)
        .map_err(|e| e.to_string())
}

pub fn delete(id: i64) -> Result<(), String> {
    db::conn().execute("DELETE FROM rules WHERE id = ?", [id]).map(drop).map_err(|e| e.to_string())
}

async fn act(action: &str, m: &MessageRow) -> Result<(), String> {
    let (account_id, thread_id) = (m.account_id, m.thread_id.clone());
    match action.split_once(':') {
        Some(("label", name)) => commands::mail_label(account_id, thread_id, name.into(), true).await,
        Some(("snooze", hours)) => {
            let hours: i64 = hours.parse().map_err(|_| format!("Bad snooze: {action}"))?;
            commands::mail_snooze(account_id, thread_id, Some(db::now_ms() + hours * 3_600_000))
        }
        _ => match action {
            "archive" => commands::mail_archive(account_id, thread_id).await,
            "star" => commands::mail_star(account_id, thread_id, true).await,
            "trash" => commands::mail_move(account_id, thread_id, sync::Target::Trash).await,
            "spam" => commands::mail_move(account_id, thread_id, sync::Target::Spam).await,
            _ => commands::mail_set_seen(m.id, true).await,
        },
    }
}

async fn run(id: i64, rules: &[Rule]) -> Result<usize, String> {
    let Some(m) = db::get_message(id)? else { return Ok(0) };
    if !m.labels.iter().any(|l| l == db::INBOX) {
        return Ok(0);
    }
    if db::sender_decision(m.from_email.as_deref().unwrap_or(""))?.as_deref() == Some("block") {
        commands::mail_archive(m.account_id, m.thread_id).await?;
        return Ok(1);
    }
    let mut done = 0;
    for rule in rules.iter().filter(|r| matches(r, &m)) {
        act(&rule.action, &m).await?;
        done += 1;
        if matches!(rule.action.as_str(), "trash" | "spam") {
            break;
        }
    }
    Ok(done)
}

pub async fn apply(ids: &[i64]) -> usize {
    let rules = match list() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("rules: {e}");
            return 0;
        }
    };
    let mut done = 0;
    for id in ids {
        match run(*id, &rules).await {
            Ok(n) => done += n,
            Err(e) => eprintln!("rules: {e}"),
        }
    }
    done
}

pub async fn run_all() -> Result<usize, String> {
    let ids: Vec<i64> = db::list_threads(None)?.iter().map(|m| m.id).collect();
    Ok(apply(&ids).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(field: &str, contains: &str) -> Rule {
        Rule { id: 1, field: field.into(), contains: contains.into(), action: "read".into() }
    }

    fn msg() -> MessageRow {
        MessageRow {
            from_addr: "Daily NEWS <a@b.c>".into(),
            subject: "Latest update".into(),
            text: Some("Quarterly Invoice attached".into()),
            labels: vec![db::INBOX.into(), "Work".into()],
            ..db::blank_message()
        }
    }

    #[test]
    fn matches_each_field() {
        let m = msg();
        assert!(matches(&rule("from", "news"), &m) && !matches(&rule("from", "latest"), &m));
        assert!(matches(&rule("subject", "UPDATE"), &m) && !matches(&rule("subject", "news"), &m));
        assert!(matches(&rule("text", "invoice"), &m) && !matches(&rule("text", "update"), &m));
        assert!(matches(&rule("label", "work"), &m) && !matches(&rule("label", "wor"), &m));
        assert!(!matches(&rule("has_attachment", ""), &m));
        assert!(matches(&rule("has_attachment", ""), &MessageRow { has_attach: 1, ..msg() }));
        assert!(!matches(&rule("list", ""), &m));
        let list = MessageRow { unsub: Some("<mailto:x@y.z>".into()), ..msg() };
        assert!(matches(&rule("list", ""), &list) && matches(&rule("list", "news"), &list) && !matches(&rule("list", "zzz"), &list));
    }

    #[test]
    fn validates_actions() {
        for ok in ["archive", "read", "star", "trash", "spam", "label:Work", "snooze:4"] {
            assert!(valid_action(ok), "{ok}");
        }
        for bad in ["", "delete", "label:", "snooze:0", "snooze:x"] {
            assert!(!valid_action(bad), "{bad}");
        }
    }
}
