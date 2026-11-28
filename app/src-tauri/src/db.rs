//! Local storage (the only storage, PRD §1): outbox of events to send, inbox of received SMS.

use rusqlite::{params, Connection};
use serde::Serialize;
use std::{path::Path, sync::Mutex};

pub const SMS_TTL_MS: u64 = 24 * 3600 * 1000; // PRD §6: SMS kept max 24h until delivered
pub const INBOX_KEEP_MS: u64 = 7 * 24 * 3600 * 1000; // PRD §6: local history default 7 days

pub struct Db(Mutex<Connection>);

#[derive(Serialize, Clone)]
pub struct InboxItem {
    pub event_id: String,
    pub sender: String,
    pub body: String,
    pub sim_label: String,
    pub at: u64,
    pub read: bool,
}

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let c = Connection::open(path)?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
             DROP TABLE IF EXISTS outbox; -- v1 single-peer outbox
             CREATE TABLE IF NOT EXISTS outbox2 (
               event_id TEXT NOT NULL, recipient TEXT NOT NULL, payload TEXT NOT NULL,
               created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, PRIMARY KEY (event_id, recipient));
             CREATE TABLE IF NOT EXISTS inbox (
               event_id TEXT PRIMARY KEY, sender TEXT NOT NULL, body TEXT NOT NULL, sim_label TEXT NOT NULL,
               at INTEGER NOT NULL, read INTEGER NOT NULL DEFAULT 0);",
        )?;
        Ok(Self(Mutex::new(c)))
    }

    /// One row per recipient device ("" = any member: the first ack clears it).
    pub fn outbox_add(&self, event_id: &str, recipient: &str, payload: &str, now: u64, ttl: u64) {
        let c = self.0.lock().unwrap();
        let _ = c.execute(
            "INSERT OR IGNORE INTO outbox2 (event_id, recipient, payload, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![event_id, recipient, payload, now as i64, (now + ttl) as i64],
        );
    }

    /// Pending payloads, oldest first. Drops expired ones first.
    pub fn outbox_pending(&self, now: u64) -> Vec<String> {
        let c = self.0.lock().unwrap();
        let _ = c.execute("DELETE FROM outbox2 WHERE expires_at < ?1", params![now as i64]);
        let mut st = c.prepare("SELECT payload FROM outbox2 ORDER BY created_at").unwrap();
        st.query_map([], |r| r.get(0)).unwrap().filter_map(Result::ok).collect()
    }

    pub fn outbox_count(&self) -> u32 {
        let c = self.0.lock().unwrap();
        c.query_row("SELECT COUNT(*) FROM outbox2", [], |r| r.get(0)).unwrap_or(0)
    }

    /// Ack from `from`: clears that recipient's copy (and an any-member copy).
    pub fn outbox_remove(&self, event_id: &str, from: &str) {
        let c = self.0.lock().unwrap();
        let _ = c.execute(
            "DELETE FROM outbox2 WHERE event_id = ?1 AND (recipient = ?2 OR recipient = '')",
            params![event_id, from],
        );
    }

    /// Returns false if the event was already stored (duplicate delivery).
    pub fn inbox_add(&self, item: &InboxItem, now: u64) -> bool {
        let c = self.0.lock().unwrap();
        let _ = c.execute("DELETE FROM inbox WHERE at < ?1", params![now.saturating_sub(INBOX_KEEP_MS) as i64]);
        c.execute(
            "INSERT OR IGNORE INTO inbox (event_id, sender, body, sim_label, at, read) VALUES (?1, ?2, ?3, ?4, ?5, 0)",
            params![item.event_id, item.sender, item.body, item.sim_label, item.at as i64],
        )
        .map(|n| n > 0)
        .unwrap_or(false)
    }

    pub fn inbox_list(&self) -> Vec<InboxItem> {
        let c = self.0.lock().unwrap();
        let mut st = c
            .prepare("SELECT event_id, sender, body, sim_label, at, read FROM inbox ORDER BY at DESC LIMIT 500")
            .unwrap();
        st.query_map([], |r| {
            Ok(InboxItem {
                event_id: r.get(0)?,
                sender: r.get(1)?,
                body: r.get(2)?,
                sim_label: r.get(3)?,
                at: r.get::<_, i64>(4)? as u64,
                read: r.get::<_, i64>(5)? != 0,
            })
        })
        .unwrap()
        .filter_map(Result::ok)
        .collect()
    }

    pub fn inbox_mark_all_read(&self) {
        let c = self.0.lock().unwrap();
        let _ = c.execute("UPDATE inbox SET read = 1 WHERE read = 0", []);
    }

    pub fn clear_all(&self) {
        let c = self.0.lock().unwrap();
        let _ = c.execute_batch("DELETE FROM outbox2; DELETE FROM inbox;");
    }
}
