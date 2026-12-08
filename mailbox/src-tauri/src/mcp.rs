use crate::{accounts, commands, db, outbox, rules, sync};
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::schemars::{self, JsonSchema};
use rmcp::{tool, tool_handler, tool_router, ServerHandler, ServiceExt};
use serde::Deserialize;
use serde_json::json;

const SEND_DELAY_MS: i64 = 60_000;

#[derive(Deserialize, JsonSchema)]
struct ListInbox {
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
struct Search {
    query: String,
}

#[derive(Deserialize, JsonSchema)]
struct ReadThread {
    account_id: i64,
    thread_id: String,
}

#[derive(Deserialize, JsonSchema)]
struct ListView {
    view: String,
    limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
struct StarThread {
    account_id: i64,
    thread_id: String,
    on: bool,
}

#[derive(Deserialize, JsonSchema)]
struct LabelThread {
    account_id: i64,
    thread_id: String,
    label: String,
    add: bool,
}

#[derive(Deserialize, JsonSchema)]
struct SnoozeThread {
    account_id: i64,
    thread_id: String,
    hours: u32,
}

#[derive(Deserialize, JsonSchema)]
struct CreateRule {
    field: String,
    contains: String,
    action: String,
}

#[derive(Deserialize, JsonSchema)]
struct Unsubscribe {
    message_id: i64,
}

#[derive(Deserialize, JsonSchema)]
struct SendEmail {
    from: String,
    to: String,
    cc: Option<String>,
    subject: String,
    text: String,
    in_reply_to: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct CancelSend {
    id: i64,
}

fn ok() -> Result<String, String> {
    Ok(json!({ "ok": true }).to_string())
}

fn summaries(rows: Vec<db::MessageRow>) -> String {
    json!(rows
        .iter()
        .map(|m| json!({
            "id": m.id, "account_id": m.account_id, "thread_id": m.thread_id, "subject": m.subject,
            "from": m.from_addr, "date": m.date, "snippet": m.snippet, "unread": m.seen == 0
        }))
        .collect::<Vec<_>>())
    .to_string()
}

#[derive(Clone)]
struct Mailbox {
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl Mailbox {
    #[tool(description = "List inbox threads, newest first")]
    fn list_inbox(&self, Parameters(p): Parameters<ListInbox>) -> Result<String, String> {
        let mut rows = db::list_threads(None)?;
        rows.truncate(p.limit.unwrap_or(50));
        Ok(summaries(rows))
    }

    #[tool(description = "Full-text search of local mail")]
    fn search(&self, Parameters(p): Parameters<Search>) -> Result<String, String> {
        db::search_local(&p.query).map(summaries)
    }

    #[tool(description = "Read all messages of a thread as plain text")]
    fn read_thread(&self, Parameters(p): Parameters<ReadThread>) -> Result<String, String> {
        let rows = db::thread_messages(p.account_id, &p.thread_id)?;
        Ok(json!(rows
            .iter()
            .map(|m| json!({
                "id": m.id, "from": m.from_addr, "to": m.to_addr, "date": m.date, "subject": m.subject,
                "message_id": m.message_id, "text": m.text
            }))
            .collect::<Vec<_>>())
        .to_string())
    }

    #[tool(description = "List the Gmail labels")]
    fn list_labels(&self) -> Result<String, String> {
        db::labels_list(None).map(|l| json!(l).to_string())
    }

    #[tool(description = "List threads in a view: inbox, sent, starred, all, drafts, snoozed, or label:<name>")]
    fn list_view(&self, Parameters(p): Parameters<ListView>) -> Result<String, String> {
        let mut rows = db::list_view(None, &p.view)?;
        rows.truncate(p.limit.unwrap_or(50));
        Ok(summaries(rows))
    }

    #[tool(description = "Changes mail: archive a thread (remove from inbox)")]
    async fn archive_thread(&self, Parameters(p): Parameters<ReadThread>) -> Result<String, String> {
        commands::mail_archive(p.account_id, p.thread_id).await.and_then(|_| ok())
    }

    #[tool(description = "Changes mail: star or unstar a thread")]
    async fn star_thread(&self, Parameters(p): Parameters<StarThread>) -> Result<String, String> {
        commands::mail_star(p.account_id, p.thread_id, p.on).await.and_then(|_| ok())
    }

    #[tool(description = "Changes mail: add or remove a Gmail label on a thread")]
    async fn label_thread(&self, Parameters(p): Parameters<LabelThread>) -> Result<String, String> {
        commands::mail_label(p.account_id, p.thread_id, p.label, p.add).await.and_then(|_| ok())
    }

    #[tool(description = "Changes mail: mark every message of a thread as read")]
    async fn mark_read(&self, Parameters(p): Parameters<ReadThread>) -> Result<String, String> {
        for m in db::thread_messages(p.account_id, &p.thread_id)?.iter().filter(|m| m.seen == 0) {
            commands::mail_set_seen(m.id, true).await?;
        }
        ok()
    }

    #[tool(description = "Changes mail: hide a thread from the inbox until N hours from now")]
    fn snooze_thread(&self, Parameters(p): Parameters<SnoozeThread>) -> Result<String, String> {
        let until = db::now_ms() + i64::from(p.hours) * 3_600_000;
        commands::mail_snooze(p.account_id, p.thread_id, Some(until)).and_then(|_| ok())
    }

    #[tool(description = "Changes mail: move a thread to Trash")]
    async fn trash_thread(&self, Parameters(p): Parameters<ReadThread>) -> Result<String, String> {
        commands::mail_move(p.account_id, p.thread_id, sync::Target::Trash).await.and_then(|_| ok())
    }

    #[tool(description = "Changes mail: add an automatic rule. field: from|subject|text|has_attachment|list|label. action: archive|read|star|trash|spam|label:<name>|snooze:<hours>")]
    fn create_rule(&self, Parameters(p): Parameters<CreateRule>) -> Result<String, String> {
        rules::add(&p.field, &p.contains, &p.action).and_then(|_| ok())
    }

    #[tool(description = "Changes mail: unsubscribe from the sender of a message (by message id) using its List-Unsubscribe header")]
    async fn unsubscribe(&self, Parameters(p): Parameters<Unsubscribe>) -> Result<String, String> {
        commands::mail_unsubscribe(p.message_id).await.map(|v| v.to_string())
    }

    #[tool(description = "Changes mail: queue an email from one of the user's accounts. It is sent after 60 seconds unless cancelled")]
    fn send_email(&self, Parameters(p): Parameters<SendEmail>) -> Result<String, String> {
        let account = accounts::list()?
            .into_iter()
            .find(|a| a.email.eq_ignore_ascii_case(p.from.trim()))
            .ok_or("Unknown from account")?;
        let draft = outbox::Draft {
            account_id: account.id,
            to: p.to,
            cc: p.cc,
            subject: p.subject,
            text: p.text,
            references: p.in_reply_to.clone(),
            in_reply_to: p.in_reply_to,
            attachments: vec![],
            calendar: None,
            ..Default::default()
        };
        let id = outbox::queue_send(&draft, db::now_ms() + SEND_DELAY_MS)?;
        Ok(json!({
            "id": id,
            "message": "Queued. It will send in 60 seconds. Cancel it in the app's Scheduled list or with cancel_send."
        })
        .to_string())
    }

    #[tool(description = "Cancel a queued email by id before it is sent")]
    fn cancel_send(&self, Parameters(p): Parameters<CancelSend>) -> Result<String, String> {
        outbox::cancel_send(p.id).map(|ok| json!({ "cancelled": ok }).to_string())
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Mailbox {}

pub async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let server = Mailbox { tool_router: Mailbox::tool_router() };
    server.serve(rmcp::transport::stdio()).await?.waiting().await?;
    Ok(())
}

fn claude_cli(script: &str) -> Result<std::process::Output, String> {
    let exe = crate::launchd::exe_path()?;
    std::process::Command::new("/bin/zsh")
        .args(["-lc", script, &exe])
        .output()
        .map_err(|e| format!("Could not run Claude Code: {e}"))
}

pub fn registered() -> bool {
    claude_cli("claude mcp get mailbox").map(|o| o.status.success()).unwrap_or(false)
}

pub fn register(on: bool) -> Result<(), String> {
    let script = if on {
        r#"claude mcp remove -s user mailbox >/dev/null 2>&1; claude mcp add -s user mailbox -- "$0" --mcp"#
    } else {
        "claude mcp remove -s user mailbox"
    };
    let out = claude_cli(script)?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}
