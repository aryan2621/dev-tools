#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--send-due") => mailbox_lib::send_due(),
        Some("--mcp") => mailbox_lib::mcp_main(),
        _ => mailbox_lib::run(),
    }
}
