//! WebSocket client for the SIMRelay Worker. URL and device id come from user settings (never hardcoded).
//! Outgoing events live in the SQLite outbox until the peer acks them; received SMS go to the inbox.

use crate::db::{Db, InboxItem, SMS_TTL_MS};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use futures_util::{SinkExt, StreamExt};
use p256::ecdsa::{signature::Signer, Signature, SigningKey};
use p256::pkcs8::EncodePublicKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{async_runtime::JoinHandle, AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest, Message};

const PING_EVERY: Duration = Duration::from_secs(50);
const READ_TIMEOUT: Duration = Duration::from_secs(120);
const SPOOL_EVERY: Duration = Duration::from_secs(2);

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Settings {
    pub relay_url: String,
    pub device_id: String,
}

#[derive(Clone, Serialize, Default)]
pub struct Status {
    pub connected: bool,
    pub last_connected: Option<u64>,
    pub peer_online: Option<bool>,
    pub peer_since: Option<u64>,
    pub last_error: Option<String>,
    pub outbox: u32,
}

/// SMS handed over by the Kotlin receiver (one JSON file per message in `sms_spool/`).
#[derive(Deserialize)]
struct SpooledSms {
    sender: String,
    body: String,
    at: u64,
    #[serde(default)]
    sim_label: String,
}

pub struct Relay {
    pub dir: PathBuf,
    key: SigningKey,
    pub db: Db,
    pub settings: Mutex<Settings>,
    pub status: Mutex<Status>,
    task: Mutex<Option<JoinHandle<()>>>,
    tx: Mutex<Option<mpsc::UnboundedSender<String>>>,
}

impl Relay {
    pub fn load(dir: PathBuf) -> Arc<Self> {
        std::fs::create_dir_all(dir.join("sms_spool")).ok();
        // TODO: wrap with Android Keystore (PRD §6); stored in app-private storage for now.
        let key_path = dir.join("device.key");
        let key = std::fs::read(&key_path)
            .ok()
            .and_then(|b| SigningKey::from_slice(&b).ok())
            .unwrap_or_else(|| {
                let k = new_key();
                std::fs::write(&key_path, k.to_bytes()).ok();
                k
            });
        let settings = std::fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| Settings { relay_url: String::new(), device_id: random_id() });
        let db = Db::open(&dir.join("simrelay.db")).expect("open database");
        let status = Status { outbox: db.outbox_count(), ..Default::default() };
        Arc::new(Self {
            dir,
            key,
            db,
            settings: Mutex::new(settings),
            status: Mutex::new(status),
            task: Mutex::new(None),
            tx: Mutex::new(None),
        })
    }

    /// Base64 SPKI DER, the format the Worker's DEVICE_KEYS secret expects.
    pub fn public_key(&self) -> String {
        B64.encode(self.key.verifying_key().to_public_key_der().unwrap().as_bytes())
    }

    pub fn save(&self, s: Settings) -> Result<(), String> {
        validate_url(&s.relay_url)?;
        let id = s.device_id.trim();
        if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("Device ID hanya boleh huruf, angka, - atau _ (maks 64)".into());
        }
        let s = Settings { relay_url: s.relay_url.trim().into(), device_id: id.into() };
        std::fs::write(self.dir.join("settings.json"), serde_json::to_vec(&s).unwrap()).map_err(|e| e.to_string())?;
        *self.settings.lock().unwrap() = s;
        Ok(())
    }

    /// (Re)start the connection loop with current settings.
    pub fn restart(self: &Arc<Self>, app: AppHandle) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
        let outbox = self.db.outbox_count();
        self.set_status(&app, |s| *s = Status { outbox, ..Default::default() });
        if self.settings.lock().unwrap().relay_url.is_empty() {
            return;
        }
        let me = self.clone();
        *self.task.lock().unwrap() = Some(tauri::async_runtime::spawn(async move { me.run(app).await }));
    }

    /// Moves SMS written by the Kotlin receiver into the outbox. Runs for the app's lifetime.
    pub fn start_spool(self: &Arc<Self>, app: AppHandle) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                if me.drain_spool() > 0 {
                    me.set_status(&app, |s| s.outbox = me.db.outbox_count());
                    me.flush();
                }
                tokio::time::sleep(SPOOL_EVERY).await;
            }
        });
    }

    fn drain_spool(&self) -> usize {
        let Ok(entries) = std::fs::read_dir(self.dir.join("sms_spool")) else { return 0 };
        let mut n = 0;
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("json") {
                continue; // skip partially written *.tmp files
            }
            if let Some(sms) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<SpooledSms>(&b).ok()) {
                let id = event_id();
                let payload = json!({
                    "type": "event", "event_id": id, "event_type": "sms",
                    "sender": sms.sender, "body": mask_otp(&sms.body), "at": sms.at, "sim_label": sms.sim_label,
                });
                self.db.outbox_add(&id, &payload.to_string(), now_ms(), SMS_TTL_MS);
                n += 1;
            }
            std::fs::remove_file(&path).ok();
        }
        n
    }

    /// Sends every pending outbox event. Safe to repeat: the peer dedupes by event_id.
    pub fn flush(&self) {
        let tx = self.tx.lock().unwrap();
        let Some(tx) = tx.as_ref() else { return };
        for p in self.db.outbox_pending(now_ms()) {
            let _ = tx.send(p);
        }
    }

    pub fn send(&self, text: String) -> Result<(), String> {
        let tx = self.tx.lock().unwrap();
        tx.as_ref().ok_or("Belum terhubung")?.send(text).map_err(|_| "Belum terhubung".to_string())
    }

    async fn run(self: Arc<Self>, app: AppHandle) {
        let mut backoff = 1u64;
        loop {
            let err = match self.connect_once(&app).await {
                Ok(()) => {
                    backoff = 1;
                    "Koneksi terputus".to_string()
                }
                Err(e) => e,
            };
            *self.tx.lock().unwrap() = None;
            self.set_status(&app, |s| {
                s.connected = false;
                s.last_error = Some(err.clone());
            });
            let jitter = now_ms() % 1000;
            tokio::time::sleep(Duration::from_millis(backoff * 1000 + jitter)).await;
            backoff = (backoff * 2).min(60);
        }
    }

    async fn connect_once(&self, app: &AppHandle) -> Result<(), String> {
        let Settings { relay_url, device_id } = self.settings.lock().unwrap().clone();
        let ts = now_ms().to_string();
        let sig: Signature = self.key.sign(format!("GET /v1/ws\n{device_id}\n{ts}").as_bytes());

        let mut req = relay_url.as_str().into_client_request().map_err(|_| "URL tidak valid".to_string())?;
        let h = req.headers_mut();
        h.insert("x-device-id", device_id.parse().map_err(|_| "Device ID tidak valid")?);
        h.insert("x-timestamp", ts.parse().unwrap());
        h.insert("x-signature", B64.encode(sig.to_bytes()).parse().unwrap());

        let (ws, _) = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(req))
            .await
            .map_err(|_| "Timeout".to_string())?
            .map_err(describe)?;
        let (mut sink, mut stream) = ws.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        *self.tx.lock().unwrap() = Some(tx);
        self.set_status(app, |s| {
            s.connected = true;
            s.last_connected = Some(now_ms());
            s.last_error = None;
        });
        self.flush();

        let mut ping = tokio::time::interval(PING_EVERY);
        loop {
            tokio::select! {
                _ = ping.tick() => sink.send(Message::text("ping")).await.map_err(describe)?,
                Some(out) = rx.recv() => sink.send(Message::text(out)).await.map_err(describe)?,
                msg = tokio::time::timeout(READ_TIMEOUT, stream.next()) => match msg {
                    Err(_) => return Err("Tidak ada respons dari relay".into()),
                    Ok(None) | Ok(Some(Ok(Message::Close(_)))) => return Ok(()),
                    Ok(Some(Err(e))) => return Err(describe(e)),
                    Ok(Some(Ok(Message::Text(t)))) => self.on_message(app, t.as_str()),
                    Ok(Some(Ok(_))) => {}
                }
            }
        }
    }

    fn on_message(&self, app: &AppHandle, text: &str) {
        if text == "pong" {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(text) else { return };
        match v["type"].as_str() {
            Some("presence") => {
                let online = v["online"].as_bool();
                self.set_status(app, |s| {
                    s.peer_online = online;
                    s.peer_since = v["at"].as_u64();
                });
                if online == Some(true) {
                    self.flush();
                }
            }
            Some("ack") => {
                if let Some(id) = v["event_id"].as_str() {
                    self.db.outbox_remove(id);
                    self.set_status(app, |s| s.outbox = self.db.outbox_count());
                }
            }
            Some("event") => self.on_event(app, &v),
            _ => {}
        }
        app.emit("relay-message", v).ok();
    }

    fn on_event(&self, app: &AppHandle, v: &Value) {
        let Some(id) = v["event_id"].as_str() else { return };
        if v["event_type"] == "sms" {
            let item = InboxItem {
                event_id: id.into(),
                sender: v["sender"].as_str().unwrap_or("?").into(),
                body: v["body"].as_str().unwrap_or("").into(),
                sim_label: v["sim_label"].as_str().unwrap_or("").into(),
                at: v["at"].as_u64().unwrap_or_else(now_ms),
                read: false,
            };
            if self.db.inbox_add(&item, now_ms()) {
                app.emit("inbox-new", &item).ok();
                // PRD §6: lock screen shows an event label only, never the sender or body.
                let _ = app.notification().builder().title("SIMRelay").body("SMS baru dari SIM target").show();
            }
        }
        // Ack every delivery, including duplicates, so the sender can clear its outbox.
        let _ = self.send(json!({"type": "ack", "event_id": id}).to_string());
    }

    fn set_status(&self, app: &AppHandle, f: impl FnOnce(&mut Status)) {
        let mut s = self.status.lock().unwrap();
        f(&mut s);
        app.emit("relay-status", s.clone()).ok();
    }
}

pub fn validate_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    let ok = url.starts_with("wss://") || (cfg!(debug_assertions) && url.starts_with("ws://"));
    if !ok {
        return Err(if cfg!(debug_assertions) { "URL harus diawali wss:// atau ws://" } else { "URL harus diawali wss://" }.into());
    }
    url.into_client_request().map(|_| ()).map_err(|_| "URL tidak valid".into())
}

/// PRD §6: OTP masked by default before it leaves the device. Masks standalone 4–8 digit runs
/// in messages that look like OTP/verification codes.
pub fn mask_otp(body: &str) -> String {
    let lower = body.to_lowercase();
    let looks_otp = ["otp", "kode", "code", "verifikasi", "verification", "pin", "token", "password", "sandi"]
        .iter()
        .any(|k| lower.contains(k));
    if !looks_otp {
        return body.into();
    }
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let len = i - start;
            let before_ok = start == 0 || !chars[start - 1].is_alphanumeric();
            let after_ok = i == chars.len() || !chars[i].is_alphanumeric();
            if (4..=8).contains(&len) && before_ok && after_ok {
                out.push_str("******");
            } else {
                out.extend(&chars[start..i]);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn describe(e: tungstenite::Error) -> String {
    match e {
        tungstenite::Error::Http(r) if r.status() == 401 => "401: kunci perangkat belum terdaftar di relay".into(),
        tungstenite::Error::Http(r) => format!("HTTP {}", r.status()),
        tungstenite::Error::Url(_) => "URL tidak valid".into(),
        e => e.to_string(),
    }
}

fn new_key() -> SigningKey {
    loop {
        let mut b = [0u8; 32];
        getrandom::fill(&mut b).expect("rng");
        if let Ok(k) = SigningKey::from_slice(&b) {
            return k;
        }
    }
}

fn hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("rng");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn random_id() -> String {
    format!("hp-{}", hex(4))
}

/// Time-ordered unique id: ms timestamp + 64 random bits.
pub fn event_id() -> String {
    format!("{:013x}-{}", now_ms(), hex(8))
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::mask_otp;

    #[test]
    fn masks_only_otp_like_messages() {
        assert_eq!(mask_otp("OTP: 482913 untuk verifikasi. Berlaku 5 menit."), "OTP: ****** untuk verifikasi. Berlaku 5 menit.");
        assert_eq!(mask_otp("Kode 1234, jangan bagikan"), "Kode ******, jangan bagikan");
        assert_eq!(mask_otp("Paket 10 GB aktif sampai 2026"), "Paket 10 GB aktif sampai 2026");
        assert_eq!(mask_otp("Your code is A1234B"), "Your code is A1234B");
        assert_eq!(mask_otp("Kode 123 456789012"), "Kode 123 456789012");
    }
}
