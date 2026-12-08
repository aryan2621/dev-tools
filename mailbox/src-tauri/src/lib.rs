mod accounts;
mod ai;
mod commands;
mod db;
mod events;
mod ics;
mod launchd;
mod mcp;
mod notify;
mod outbox;
mod rules;
mod sync;
mod templates;
mod unsub;

use std::time::Duration;
use tauri::Manager;

pub fn send_due() {
    if let Err(e) = db::init(&db::data_dir()) {
        eprintln!("db: {e}");
        return;
    }
    tauri::async_runtime::block_on(outbox::run_due());
}

pub fn mcp_main() {
    if let Err(e) = db::init(&db::data_dir()) {
        eprintln!("db: {e}");
        return;
    }
    if let Err(e) = tauri::async_runtime::block_on(mcp::serve()) {
        eprintln!("mcp: {e}");
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            db::init(&app.path().app_data_dir()?)?;
            events::init(app.handle().clone());
            outbox::start();
            tauri::async_runtime::spawn(async {
                let mut tick = tokio::time::interval(Duration::from_secs(30));
                loop {
                    tick.tick().await;
                    events::mail_changed();
                }
            });
            std::thread::spawn(accounts::start_all);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::accounts_list,
            commands::accounts_syncing,
            commands::accounts_add,
            commands::accounts_remove,
            commands::settings_get,
            commands::settings_set,
            commands::mail_list,
            commands::labels_list,
            commands::mail_star,
            commands::mail_pin,
            commands::mail_label,
            commands::mail_move,
            commands::mail_load_older,
            commands::mail_thread,
            commands::mail_set_seen,
            commands::mail_archive,
            commands::mail_snooze,
            commands::mail_search,
            commands::mail_send,
            commands::mail_cancel_send,
            commands::ai_run,
            commands::ai_key_set,
            commands::ai_key_status,
            commands::templates_list,
            commands::templates_save,
            commands::templates_delete,
            commands::invite_parse,
            commands::invite_respond,
            commands::outbox_list,
            commands::background_sender_get,
            commands::background_sender_set,
            commands::app_exe_path,
            commands::mcp_registered,
            commands::mcp_register,
            commands::rules_list,
            commands::rules_add,
            commands::rules_delete,
            commands::rules_run_all,
            commands::sender_decide,
            commands::screener_list,
            commands::mail_unsubscribe,
            commands::mail_mark_all_read,
            commands::mail_attachment_save,
            commands::draft_save,
            commands::draft_delete,
            commands::draft_open,
            commands::mail_archive_replied,
            commands::signature_get,
            commands::signature_set,
            commands::image_sender_allowed,
            commands::image_sender_allow
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
