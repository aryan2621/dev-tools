# Mailbox

**A fast, private Gmail client for macOS. Several accounts in one inbox, a screener for new senders, rules, scheduled sends and AI help, all on your computer.**

- **Accounts**: add Gmail accounts with an app password and read them together or one at a time.
- **Views**: Inbox, Starred, Pinned, Snoozed, Sent, Drafts, All Mail and your Gmail labels.
- **Screener**: mail from new senders waits until you allow or block them.
- **Triage**: archive, star, pin, snooze, label, trash or report spam, alone or in bulk, with keyboard shortcuts.
- **Compose**: Markdown, attachments, templates, signatures per account, send later, undo send and "remind me if no reply".
- **Rules**: if a message matches its sender, subject, text, label, mailing list or has an attachment, then label, archive, star, mark read, trash or mark it spam.
- **AI** (optional, your Claude API key): summarize a conversation or draft a reply.
- **Private**: remote images are blocked until you allow them, passwords stay in the macOS Keychain, and mail is cached in a local SQLite file.
- **MCP server**: `Mailbox --mcp` lets an AI assistant search, read and triage your mail.

Build from source (no installer yet).

## Build from source

Needs Node 22+ and the Rust toolchain.

```bash
cd mailbox
npm install
npm run dev
```

`npm test` runs the frontend tests and `cargo test --manifest-path src-tauri/Cargo.toml` runs the Rust tests.

## Adding a Gmail account

1. Turn on 2-Step Verification for the Google account.
2. Create an app password at myaccount.google.com/apppasswords.
3. In Mailbox, click **+ Add account** and paste the app password. It is stored in the macOS Keychain.
