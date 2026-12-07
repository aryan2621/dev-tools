use crate::accounts::{self, Account};
use crate::db::{self, MessageRow, Settings};
use crate::outbox::{self, Draft};
use crate::{ai, events, launchd, sync};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendResult {
    id: i64,
    send_at: i64,
}

#[tauri::command]
pub fn accounts_list() -> Result<Vec<Account>, String> {
    accounts::list()
}

#[tauri::command]
pub fn accounts_syncing() -> Vec<i64> {
    crate::sync::syncing()
}

#[tauri::command]
pub async fn accounts_add(email: String, pass: String, name: String) -> Result<Account, String> {
    accounts::add(email, pass, name).await
}

#[tauri::command]
pub fn accounts_remove(id: i64) -> Result<(), String> {
    accounts::remove(id)
}

#[tauri::command]
pub fn settings_get() -> Result<Settings, String> {
    db::get_settings()
}

#[tauri::command]
pub fn settings_set(s: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    db::set_settings(s)
}

#[tauri::command]
pub fn mail_list(account_id: Option<i64>) -> Result<Vec<MessageRow>, String> {
    db::list_threads(account_id)
}

#[tauri::command]
pub fn mail_thread(account_id: i64, thread_id: String) -> Result<Vec<MessageRow>, String> {
    db::thread_messages(account_id, &thread_id)
}

#[tauri::command]
pub async fn mail_set_seen(id: i64, seen: bool) -> Result<(), String> {
    let Some(m) = db::get_message(id)? else { return Ok(()) };
    if (m.seen != 0) == seen {
        return Ok(());
    }
    sync::set_seen(m.account_id, &m.folder, m.uid as u32, seen).await?;
    db::mark_seen(id, m.account_id, m.message_id.as_deref(), seen)?;
    events::mail_changed();
    Ok(())
}

#[tauri::command]
pub async fn mail_archive(account_id: i64, thread_id: String) -> Result<(), String> {
    sync::archive(account_id, db::inbox_uids(account_id, &thread_id)?).await?;
    db::mark_archived(account_id, &thread_id)?;
    events::mail_changed();
    Ok(())
}

#[tauri::command]
pub fn mail_snooze(account_id: i64, thread_id: String, until: Option<i64>) -> Result<(), String> {
    db::snooze(account_id, &thread_id, until)?;
    events::mail_changed();
    Ok(())
}

#[tauri::command]
pub async fn mail_search(q: String) -> Result<Vec<MessageRow>, String> {
    let local = db::search_local(&q)?;
    if !local.is_empty() || q.trim().is_empty() {
        return Ok(local);
    }
    let mut out = vec![];
    for f in sync::server_search(q.trim(), 20).await? {
        out.extend(db::messages_by_uid(f.account_id, &f.folder, &f.uids)?);
    }
    out.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(out)
}

#[tauri::command]
pub fn mail_send(draft: Draft, send_at: Option<i64>) -> Result<SendResult, String> {
    let send_at = match send_at {
        Some(t) => t,
        None => db::now_ms() + db::get_settings()?.undo_seconds.parse::<i64>().unwrap_or(10) * 1000,
    };
    Ok(SendResult { id: outbox::queue_send(&draft, send_at)?, send_at })
}

#[tauri::command]
pub fn mail_cancel_send(id: i64) -> Result<bool, String> {
    outbox::cancel_send(id)
}

#[tauri::command]
pub async fn ai_run(req_id: String, kind: String, account_id: i64, thread_id: String) -> Result<(), String> {
    let msgs = db::thread_messages(account_id, &thread_id)?;
    if msgs.is_empty() {
        return Err("Thread not found".into());
    }
    let (acc, _) = accounts::get(account_id)?;
    let model = db::get_settings()?.ollama_model;
    ai::run(&req_id, &kind, &acc.email, ai::thread_to_prompt(&msgs, 10, 4000), &model).await
}

#[tauri::command]
pub fn outbox_list() -> Result<Vec<outbox::Pending>, String> {
    outbox::list_pending()
}

#[tauri::command]
pub fn background_sender_get() -> bool {
    launchd::status()
}

#[tauri::command]
pub fn background_sender_set(on: bool) -> Result<(), String> {
    if on {
        launchd::enable()
    } else {
        launchd::disable()
    }
}

#[tauri::command]
pub fn app_exe_path() -> Result<String, String> {
    launchd::exe_path()
}
