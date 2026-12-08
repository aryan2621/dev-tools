CREATE TABLE IF NOT EXISTS accounts (
  id INTEGER PRIMARY KEY, email TEXT UNIQUE NOT NULL, name TEXT);
CREATE TABLE IF NOT EXISTS folders (
  account_id INTEGER NOT NULL, path TEXT NOT NULL, uid_validity TEXT, last_uid INTEGER NOT NULL DEFAULT 0,
  modseq INTEGER, PRIMARY KEY (account_id, path));
CREATE TABLE IF NOT EXISTS labels (
  account_id INTEGER NOT NULL, name TEXT NOT NULL, PRIMARY KEY (account_id, name));
CREATE TABLE IF NOT EXISTS messages (
  id INTEGER PRIMARY KEY, account_id INTEGER NOT NULL, uid INTEGER NOT NULL,
  thread_id TEXT NOT NULL, message_id TEXT, refs TEXT,
  subject TEXT, from_addr TEXT, to_addr TEXT, date INTEGER, snippet TEXT, text TEXT, html TEXT,
  seen INTEGER NOT NULL DEFAULT 0, flagged INTEGER NOT NULL DEFAULT 0, pinned INTEGER NOT NULL DEFAULT 0,
  snoozed_until INTEGER, remind_at INTEGER, labels TEXT NOT NULL DEFAULT '[]',
  from_email TEXT, gm_thrid TEXT, unsub TEXT, unsub_post INTEGER NOT NULL DEFAULT 0, ics TEXT,
  has_attach INTEGER NOT NULL DEFAULT 0, attachments TEXT,
  UNIQUE (account_id, uid));
CREATE INDEX IF NOT EXISTS messages_from ON messages (from_email);
CREATE INDEX IF NOT EXISTS messages_thread ON messages (account_id, thread_id);
CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
  subject, from_addr, to_addr, text, content='messages', content_rowid='id');
CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
  INSERT INTO messages_fts (rowid, subject, from_addr, to_addr, text)
  VALUES (new.id, new.subject, new.from_addr, new.to_addr, new.text);
END;
CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
  INSERT INTO messages_fts (messages_fts, rowid, subject, from_addr, to_addr, text)
  VALUES ('delete', old.id, old.subject, old.from_addr, old.to_addr, old.text);
END;
CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE OF subject, from_addr, to_addr, text ON messages BEGIN
  INSERT INTO messages_fts (messages_fts, rowid, subject, from_addr, to_addr, text)
  VALUES ('delete', old.id, old.subject, old.from_addr, old.to_addr, old.text);
  INSERT INTO messages_fts (rowid, subject, from_addr, to_addr, text)
  VALUES (new.id, new.subject, new.from_addr, new.to_addr, new.text);
END;
CREATE TABLE IF NOT EXISTS outbox (
  id INTEGER PRIMARY KEY, account_id INTEGER NOT NULL, payload TEXT NOT NULL, send_at INTEGER NOT NULL,
  claimed INTEGER NOT NULL DEFAULT 0, error TEXT);
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS rules (
  id INTEGER PRIMARY KEY, field TEXT NOT NULL CHECK (field IN ('from', 'subject')), contains TEXT NOT NULL,
  action TEXT NOT NULL CHECK (action IN ('archive', 'read')));
CREATE TABLE IF NOT EXISTS senders (
  email TEXT PRIMARY KEY, decision TEXT NOT NULL CHECK (decision IN ('allow', 'block')));
CREATE TABLE IF NOT EXISTS templates (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, subject TEXT NOT NULL DEFAULT '', text TEXT NOT NULL DEFAULT '');

CREATE TABLE IF NOT EXISTS image_senders (email TEXT PRIMARY KEY);

CREATE TABLE IF NOT EXISTS reminders (
  account_id INTEGER NOT NULL, message_id TEXT NOT NULL, remind_at INTEGER NOT NULL,
  PRIMARY KEY (account_id, message_id)
);
