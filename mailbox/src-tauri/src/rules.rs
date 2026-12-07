use crate::{commands, db};
use serde::Serialize;

#[derive(Serialize)]
pub struct Rule {
    id: i64,
    field: String,
    contains: String,
    action: String,
}

fn matches(rule: &Rule, from: &str, subject: &str) -> bool {
    let haystack = if rule.field == "from" { from } else { subject };
    haystack.to_lowercase().contains(&rule.contains.to_lowercase())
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
    if contains.trim().is_empty() {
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

async fn run(id: i64, rules: &[Rule]) -> Result<(), String> {
    let Some(m) = db::get_message(id)? else { return Ok(()) };
    if !m.labels.iter().any(|l| l == db::INBOX) {
        return Ok(());
    }
    if db::sender_decision(m.from_email.as_deref().unwrap_or(""))?.as_deref() == Some("block") {
        return commands::mail_archive(m.account_id, m.thread_id).await;
    }
    for rule in rules.iter().filter(|r| matches(r, &m.from_addr, &m.subject)) {
        match rule.action.as_str() {
            "archive" => commands::mail_archive(m.account_id, m.thread_id.clone()).await?,
            _ => commands::mail_set_seen(id, true).await?,
        }
    }
    Ok(())
}

pub async fn apply(ids: &[i64]) {
    let rules = match list() {
        Ok(r) => r,
        Err(e) => return eprintln!("rules: {e}"),
    };
    for id in ids {
        if let Err(e) = run(*id, &rules).await {
            eprintln!("rules: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_is_case_insensitive_on_chosen_field() {
        let rule = |field: &str| Rule { id: 1, field: field.into(), contains: "News".into(), action: "read".into() };
        assert!(matches(&rule("from"), "Daily NEWS <a@b.c>", "hi"));
        assert!(!matches(&rule("from"), "a@b.c", "news"));
        assert!(matches(&rule("subject"), "a@b.c", "Latest news"));
    }
}
