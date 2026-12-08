use serde::Serialize;
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter};

static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn init(app: AppHandle) {
    APP.set(app).ok();
}

pub fn emit<P: Serialize + Clone>(event: &str, payload: P) {
    if let Some(app) = APP.get() {
        app.emit(event, payload).ok();
    }
}

pub fn app() -> Option<&'static AppHandle> {
    APP.get()
}

pub fn mail_changed() {
    emit("mail:changed", ());
    crate::notify::update_badge();
}

pub fn toast(msg: impl Into<String>) {
    emit("toast", msg.into())
}
