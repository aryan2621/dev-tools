CREATE TABLE IF NOT EXISTS accounts (
  id INTEGER PRIMARY KEY, email TEXT UNIQUE NOT NULL, name TEXT);
CREATE TABLE IF NOT EXISTS folders (
  account_id INTEGER NOT NULL, path TEXT NOT NULL, uid_validity TEXT, last_uid INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (account_id, path));
CREATE TABLE IF NOT EXISTS messages (
  id INTEGER PRIMARY KEY, account_id INTEGER NOT NULL, folder TEXT NOT NULL, uid INTEGER NOT NULL,
  thread_id TEXT NOT NULL, message_id TEXT, refs TEXT,
  subject TEXT, from_addr TEXT, to_addr TEXT, date INTEGER, snippet TEXT, text TEXT, html TEXT,
  seen INTEGER NOT NULL DEFAULT 0, snoozed_until INTEGER, archived INTEGER NOT NULL DEFAULT 0,
  UNIQUE (account_id, folder, uid));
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
