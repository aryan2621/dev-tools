use crate::{db, events, sync};
use keyring::Entry;
use serde::Serialize;

const SERVICE: &str = "com.mailbox.app";

#[derive(Serialize)]
pub struct Account {
    pub id: i64,
    pub email: String,
    pub name: Option<String>,
}

pub fn list() -> Result<Vec<Account>, String> {
    let c = db::conn();
    let mut stmt = c.prepare("SELECT id, email, name FROM accounts ORDER BY id").map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok(Account { id: r.get(0)?, email: r.get(1)?, name: r.get(2)? }))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub fn entry(email: &str) -> Result<Entry, String> {
    Entry::new(SERVICE, email).map_err(|e| e.to_string())
}

pub fn get(id: i64) -> Result<(Account, String), String> {
    let acc = list()?.into_iter().find(|a| a.id == id).ok_or("Unknown account")?;
    let pass = entry(&acc.email)?.get_password().map_err(|e| e.to_string())?;
    Ok((acc, pass))
}

pub async fn add(email: String, pass: String, name: String) -> Result<Account, String> {
    let email = email.trim().to_lowercase();
    let pass: String = pass.split_whitespace().collect();
    let valid = email.split_once('@').is_some_and(|(u, d)| !u.is_empty() && !d.is_empty() && !email.contains(char::is_whitespace));
    if !valid || pass.is_empty() {
        return Err("Enter an email and app password".into());
    }
    sync::probe(&email, &pass).await?;
    let name = Some(name.trim().to_string()).filter(|n| !n.is_empty());
    entry(&email)?.set_password(&pass).map_err(|e| e.to_string())?;
    let id = {
        let c = db::conn();
        c.execute("INSERT INTO accounts (email, name) VALUES (?, ?)", (&email, &name)).map_err(|e| e.to_string())?;
        c.last_insert_rowid()
    };
    sync::start(id, email.clone(), pass);
    Ok(Account { id, email, name })
}

pub fn remove(id: i64) -> Result<(), String> {
    let email = list()?.into_iter().find(|a| a.id == id).map(|a| a.email);
    sync::stop(id);
    {
        let mut c = db::conn();
        let tx = c.transaction().map_err(|e| e.to_string())?;
        for t in ["messages", "folders", "outbox", "labels", "reminders"] {
            tx.execute(&format!("DELETE FROM {t} WHERE account_id = ?"), [id]).map_err(|e| e.to_string())?;
        }
        tx.execute("DELETE FROM settings WHERE key IN ('signature:' || ?1, 'backfill:' || ?1)", [id]).map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM accounts WHERE id = ?", [id]).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    if let Some(email) = email {
        entry(&email)?.delete_credential().ok();
    }
    events::mail_changed();
    Ok(())
}

pub fn start_all() {
    for a in list().unwrap_or_default() {
        if let Ok((a, pass)) = get(a.id) {
            sync::start(a.id, a.email, pass);
        }
    }
}
