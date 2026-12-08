use crate::{db, events};
use tauri::Manager;
use tauri_plugin_notification::NotificationExt;

const MAX_INDIVIDUAL: usize = 3;

pub fn update_badge() {
    let Some(app) = events::app() else { return };
    let Some(win) = app.get_webview_window("main") else { return };
    let n = db::unread_inbox_threads();
    win.set_badge_count(Some(n).filter(|n| *n > 0)).ok();
}

fn unread_incoming(ids: &[i64]) -> Vec<(String, String)> {
    let c = db::conn();
    ids.iter()
        .filter_map(|id| {
            c.query_row(
                &format!(
                    "SELECT COALESCE(m.from_addr, ''), COALESCE(m.subject, '') FROM messages m JOIN accounts a ON a.id = m.account_id
                     WHERE m.id = ? AND m.seen = 0 AND COALESCE(m.from_email, '') <> LOWER(a.email) AND {}",
                    db::has_label("m", db::INBOX)
                ),
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()
        })
        .collect()
}

pub fn new_mail(added: &[i64]) {
    let Some(app) = events::app() else { return };
    let focused = app.get_webview_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false);
    if focused || added.is_empty() || db::get_setting("notify") == "0" {
        return;
    }
    let items = unread_incoming(added);
    let n = app.notification();
    if items.len() > MAX_INDIVIDUAL {
        n.builder().title("Mailbox").body(format!("{} new messages", items.len())).show().ok();
        return;
    }
    for (from, subject) in items {
        n.builder().title(format!("{from} — {subject}")).show().ok();
    }
}
