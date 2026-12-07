mod accounts;
mod ai;
mod commands;
mod db;
mod events;
mod outbox;
mod rules;
mod sync;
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

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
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
            accounts::start_all();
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
            commands::mail_thread,
            commands::mail_set_seen,
            commands::mail_archive,
            commands::mail_snooze,
            commands::mail_search,
            commands::mail_send,
            commands::mail_cancel_send,
            commands::ai_run,
            commands::rules_list,
            commands::rules_add,
            commands::rules_delete,
            commands::sender_decide,
            commands::screener_list,
            commands::mail_unsubscribe
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
