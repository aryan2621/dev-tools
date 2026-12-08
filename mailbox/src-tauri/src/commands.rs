use crate::accounts::{self, Account};
use crate::db::{self, MessageRow, Settings};
use crate::outbox::{self, Draft};
use crate::rules::{self, Rule};
use crate::templates::{self, Template};
use crate::{ai, events, ics, launchd, sync, unsub};
use mail_parser::{MessageParser, MimeHeaders};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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
pub fn mail_list(account_id: Option<i64>, view: Option<String>) -> Result<Vec<MessageRow>, String> {
    db::list_view(account_id, view.as_deref().unwrap_or("inbox"))
}

#[tauri::command]
pub fn labels_list(account_id: Option<i64>) -> Result<Vec<String>, String> {
    db::labels_list(account_id)
}

#[tauri::command]
pub async fn mail_star(account_id: i64, thread_id: String, on: bool) -> Result<(), String> {
    sync::set_flagged(account_id, &db::thread_uids(account_id, &thread_id)?, on).await?;
    db::set_thread_flag(account_id, &thread_id, "flagged", on)?;
    events::mail_changed();
    Ok(())
}

#[tauri::command]
pub fn mail_pin(account_id: i64, thread_id: String, on: bool) -> Result<(), String> {
    db::set_thread_flag(account_id, &thread_id, "pinned", on)?;
    events::mail_changed();
    Ok(())
}

#[tauri::command]
pub async fn mail_label(account_id: i64, thread_id: String, label: String, add: bool) -> Result<(), String> {
    sync::set_label(account_id, &db::thread_uids(account_id, &thread_id)?, &label, add).await?;
    if add {
        db::update_labels(account_id, &thread_id, &[&label], &[])?;
    } else {
        db::update_labels(account_id, &thread_id, &[], &[&label])?;
    }
    events::mail_changed();
    Ok(())
}

#[tauri::command]
pub async fn mail_move(account_id: i64, thread_id: String, target: sync::Target) -> Result<(), String> {
    sync::move_to(account_id, &db::thread_uids(account_id, &thread_id)?, target).await?;
    db::delete_thread(account_id, &thread_id)?;
    events::mail_changed();
    Ok(())
}

#[tauri::command]
pub async fn mail_load_older(account_id: Option<i64>) -> Result<usize, String> {
    sync::load_older(account_id).await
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
    sync::set_seen(m.account_id, m.uid as u32, seen).await?;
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
        out.extend(db::messages_by_uid(f.account_id, &f.uids)?);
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
    ai::run(&req_id, &kind, &acc.email, ai::thread_to_prompt(&msgs, 10, 4000), &db::get_settings()?).await
}

#[tauri::command]
pub fn ai_key_set(provider: String, key: String) -> Result<(), String> {
    ai::key_set(&provider, key.trim())
}

#[tauri::command]
pub fn ai_key_status(provider: String) -> Result<bool, String> {
    ai::key_status(&provider)
}

#[tauri::command]
pub fn templates_list() -> Result<Vec<Template>, String> {
    templates::list()
}

#[tauri::command]
pub fn templates_save(name: String, subject: String, text: String) -> Result<Template, String> {
    templates::save(name, subject, text)
}

#[tauri::command]
pub fn templates_delete(id: i64) -> Result<(), String> {
    templates::delete(id)
}

fn invite_of(id: i64) -> Result<(MessageRow, ics::Invite), String> {
    let m = db::get_message(id)?.ok_or("Message not found")?;
    let inv = m.ics.as_deref().and_then(ics::parse).ok_or("No invitation in this message")?;
    Ok((m, inv))
}

#[tauri::command]
pub fn invite_parse(id: i64) -> Result<ics::Invite, String> {
    invite_of(id).map(|(_, inv)| inv)
}

#[tauri::command]
pub fn invite_respond(id: i64, accept: bool) -> Result<i64, String> {
    let (m, inv) = invite_of(id)?;
    let acc = accounts::list()?.into_iter().find(|a| a.id == m.account_id).ok_or("Unknown account")?;
    let (verb, word) = if accept { ("Accepted", "accepted") } else { ("Declined", "declined") };
    let draft = Draft {
        account_id: m.account_id,
        to: inv.organizer.clone(),
        cc: None,
        subject: format!("{verb}: {}", inv.summary),
        text: format!("{} has {word} this invitation.", acc.name.as_deref().unwrap_or(&acc.email)),
        in_reply_to: m.message_id.clone(),
        references: None,
        attachments: vec![],
        calendar: Some(ics::reply(&inv, &acc.email, accept, db::now_ms())),
        ..Default::default()
    };
    outbox::queue_send(&draft, db::now_ms())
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

#[tauri::command]
pub async fn mcp_registered() -> bool {
    tauri::async_runtime::spawn_blocking(crate::mcp::registered).await.unwrap_or(false)
}

#[tauri::command]
pub async fn mcp_register(on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::mcp::register(on)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn rules_list() -> Result<Vec<Rule>, String> {
    rules::list()
}

#[tauri::command]
pub fn rules_add(field: String, contains: String, action: String) -> Result<(), String> {
    rules::add(&field, &contains, &action)
}

#[tauri::command]
pub fn rules_delete(id: i64) -> Result<(), String> {
    rules::delete(id)
}

#[tauri::command]
pub async fn rules_run_all() -> Result<usize, String> {
    rules::run_all().await
}

#[tauri::command]
pub async fn sender_decide(email: String, decision: String) -> Result<(), String> {
    let threads = db::set_sender(&email.to_lowercase(), &decision)?;
    if decision == "block" {
        for (account_id, thread_id) in threads {
            mail_archive(account_id, thread_id).await?;
        }
    }
    events::mail_changed();
    Ok(())
}

#[tauri::command]
pub fn screener_list(account_id: Option<i64>) -> Result<Vec<MessageRow>, String> {
    db::screener_threads(account_id)
}

#[tauri::command]
pub async fn draft_save(draft: Draft, replaces: Option<String>) -> Result<String, String> {
    let (from, _, _) = outbox::from_mailbox(draft.account_id)?;
    let id = outbox::new_message_id();
    let raw = outbox::build_message(&draft, from, &id, true)?.formatted();
    sync::save_draft(draft.account_id, raw, replaces.as_deref()).await?;
    Ok(id)
}

#[tauri::command]
pub async fn draft_delete(account_id: i64, message_id: String) -> Result<(), String> {
    sync::delete_draft(account_id, &message_id).await
}

#[tauri::command]
pub async fn draft_open(id: i64) -> Result<Draft, String> {
    let m = db::get_message(id)?.ok_or("Draft not found")?;
    sync::open_draft(m.account_id, m.uid as u32).await
}

#[tauri::command]
pub async fn mail_archive_replied(account_id: i64, in_reply_to: String) -> Result<(), String> {
    mail_archive(account_id, db::thread_of(account_id, &in_reply_to)?).await
}

#[tauri::command]
pub fn signature_get(account_id: i64) -> String {
    db::get_setting(&format!("signature:{account_id}"))
}

#[tauri::command]
pub fn signature_set(account_id: i64, text: String) -> Result<(), String> {
    db::set_setting(&format!("signature:{account_id}"), &text)
}

#[tauri::command]
pub fn image_sender_allowed(email: String) -> bool {
    db::image_sender_allowed(&email)
}

#[tauri::command]
pub fn image_sender_allow(email: String) -> Result<(), String> {
    db::image_sender_allow(&email)
}

#[tauri::command]
pub async fn mail_unsubscribe(id: i64) -> Result<serde_json::Value, String> {
    unsub::run(id).await
}

#[tauri::command]
pub async fn mail_mark_all_read(account_id: Option<i64>, view: String) -> Result<(), String> {
    let mut by_account: BTreeMap<i64, Vec<u32>> = BTreeMap::new();
    for (acc, uid) in db::unread_in_view(account_id, &view)? {
        by_account.entry(acc).or_default().push(uid);
    }
    for (acc, uids) in by_account {
        sync::store(acc, &uids, "+FLAGS (\\Seen)").await?;
        db::mark_seen_uids(acc, &uids)?;
    }
    events::mail_changed();
    Ok(())
}

fn free_path(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let clean = Path::new(name).file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty()).unwrap_or("attachment");
    let (stem, ext) = match clean.rfind('.') {
        Some(i) if i > 0 => (&clean[..i], &clean[i..]),
        _ => (clean, ""),
    };
    let first = dir.join(clean);
    if !taken(&first) {
        return first;
    }
    (1..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !taken(p)).unwrap()
}

#[tauri::command]
pub async fn mail_attachment_save(id: i64, index: usize) -> Result<String, String> {
    let m = db::get_message(id)?.ok_or("Message not found")?;
    let raw = sync::fetch_raw(m.account_id, m.uid as u32).await?;
    let msg = MessageParser::default().parse(&raw).ok_or("Could not parse message")?;
    let part = msg.attachments().nth(index).ok_or("Attachment not found")?;
    let dir = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Downloads");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = free_path(&dir, part.attachment_name().unwrap_or("attachment"), |p| p.exists());
    std::fs::write(&path, part.contents()).map_err(|e| e.to_string())?;
    tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_path_avoids_clobbering() {
        let dir = Path::new("/d");
        let taken = |names: &'static [&'static str]| move |p: &Path| names.iter().any(|n| p == dir.join(n));
        assert_eq!(free_path(dir, "a.pdf", taken(&[])), dir.join("a.pdf"));
        assert_eq!(free_path(dir, "a.pdf", taken(&["a.pdf"])), dir.join("a (1).pdf"));
        assert_eq!(free_path(dir, "a.pdf", taken(&["a.pdf", "a (1).pdf"])), dir.join("a (2).pdf"));
        assert_eq!(free_path(dir, "noext", taken(&["noext"])), dir.join("noext (1)"));
        assert_eq!(free_path(dir, "../x.txt", taken(&[])), dir.join("x.txt"));
    }
}
