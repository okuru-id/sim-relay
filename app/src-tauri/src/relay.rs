//! WebSocket client for the SIMRelay Worker (one family group, any number of devices).
//! URL and device id come from user settings (never hardcoded). A device joins once with a
//! join key (status-page QR or a member's invite QR) and reconnects with the token it got back.
//! Outgoing events live in the SQLite outbox, one row per recipient, until that recipient acks.

use crate::db::{Db, InboxItem, SMS_TTL_MS};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use futures_util::{SinkExt, StreamExt};
use p256::ecdsa::SigningKey;
use p256::pkcs8::EncodePublicKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{async_runtime::JoinHandle, AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest, Message};

const PING_EVERY: Duration = Duration::from_secs(50);
const READ_TIMEOUT: Duration = Duration::from_secs(120);
const SPOOL_EVERY: Duration = Duration::from_secs(2);
/// How often a sharing phone sends its position.
const LOCATION_EVERY: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Settings {
    pub relay_url: String,
    pub device_id: String,
    /// Shown to the other members.
    #[serde(default)]
    pub name: String,
    /// One-shot join key (status-page QR or invite code); cleared once a token is issued.
    #[serde(default)]
    pub relay_key: String,
    /// Device token from the relay's `welcome`; used for every reconnect.
    #[serde(default)]
    pub token: String,
    /// Share this phone's location with the group (periodically and on request).
    #[serde(default)]
    pub share_location: bool,
}

/// Another device of the family group, as reported by the relay (`members`).
#[derive(Clone, Serialize, Deserialize)]
pub struct Member {
    pub device_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub public_key: String,
    #[serde(default)]
    pub online: bool,
    #[serde(default)]
    pub seen_at: u64,
    /// The group's main (first) device; other members can't remove it.
    #[serde(default)]
    pub main: bool,
}

#[derive(Clone, Serialize, Default)]
pub struct Status {
    pub connected: bool,
    pub last_connected: Option<u64>,
    pub last_error: Option<String>,
    pub outbox: u32,
    /// Has a device token (member of the group).
    pub joined: bool,
    pub members: Vec<Member>,
    /// This phone is the group's main device.
    pub is_main: bool,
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
    /// UI to update; absent while the app runs headless from RelayService (boot, sticky restart).
    app: Mutex<Option<AppHandle>>,
    /// Calls a method on the Kotlin `Core` (`notifySms`, `notifySos(name)`, `requestLocation`,
    /// `ensureLocationPermission`), with an optional string argument; set by the Android side,
    /// works with or without UI.
    pub notifier: OnceLock<Box<dyn Fn(&str, Option<&str>) + Send + Sync>>,
    /// Last location per member: `{lat, lon, acc, at}` or `{off: true, at}`.
    pub locations: Mutex<serde_json::Map<String, Value>>,
    /// Waiting `invite()` call.
    invite_wait: Mutex<Option<oneshot::Sender<String>>>,
}

static CORE: OnceLock<Arc<Relay>> = OnceLock::new();

/// The one relay per process. Started by whichever comes first: the Tauri UI or RelayService.
pub fn core(dir: PathBuf) -> Arc<Relay> {
    CORE.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let r = Relay::load(dir);
        r.restart();
        r.start_spool();
        r
    })
    .clone()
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
        let settings: Settings = std::fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| Settings { device_id: random_id(), ..Default::default() });
        // Last known members (offline too), so SMS can be queued per recipient before connecting.
        let members: Vec<Member> = std::fs::read(dir.join("members.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let locations = std::fs::read(dir.join("locations.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let db = Db::open(&dir.join("simrelay.db")).expect("open database");
        let status = Status { outbox: db.outbox_count(), joined: !settings.token.is_empty(), members, ..Default::default() };
        Arc::new(Self {
            dir,
            key,
            db,
            settings: Mutex::new(settings),
            status: Mutex::new(status),
            task: Mutex::new(None),
            tx: Mutex::new(None),
            app: Mutex::new(None),
            notifier: OnceLock::new(),
            locations: Mutex::new(locations),
            invite_wait: Mutex::new(None),
        })
    }

    /// Connects the UI: from now on status/messages are pushed to it.
    pub fn attach(&self, app: AppHandle) {
        *self.app.lock().unwrap() = Some(app);
        let s = self.status.lock().unwrap().clone();
        self.emit("relay-status", s);
    }

    fn emit<S: Serialize + Clone>(&self, event: &str, payload: S) {
        if let Some(app) = self.app.lock().unwrap().as_ref() {
            app.emit(event, payload).ok();
        }
    }

    /// Base64 SPKI DER of this device's P-256 key (shared with the group, for E2EE).
    pub fn public_key(&self) -> String {
        B64.encode(self.key.verifying_key().to_public_key_der().unwrap().as_bytes())
    }

    fn write_settings(&self, s: Settings) -> Result<(), String> {
        std::fs::write(self.dir.join("settings.json"), serde_json::to_vec(&s).unwrap()).map_err(|e| e.to_string())?;
        *self.settings.lock().unwrap() = s;
        Ok(())
    }

    /// User-editable settings (URL, device id, name). Token and join key are kept.
    pub fn save(&self, relay_url: &str, device_id: &str, name: &str) -> Result<(), String> {
        let relay_url = &normalize_url(relay_url);
        validate_url(relay_url)?;
        let id = device_id.trim();
        if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("Device ID hanya boleh huruf, angka, - atau _ (maks 64)".into());
        }
        let mut s = self.settings.lock().unwrap().clone();
        if s.device_id != id || s.relay_url != relay_url.trim() {
            s.token.clear(); // the token and member list belong to the old id/relay
            std::fs::remove_file(self.dir.join("members.json")).ok();
            self.set_status(|st| st.members.clear());
        }
        s.relay_url = relay_url.trim().into();
        s.device_id = id.into();
        s.name = name.trim().chars().take(40).collect();
        self.write_settings(s)
    }

    /// (Re)start the connection loop with current settings.
    pub fn restart(self: &Arc<Self>) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
        *self.tx.lock().unwrap() = None;
        let (outbox, joined) = (self.db.outbox_count(), !self.settings.lock().unwrap().token.is_empty());
        self.set_status(|s| {
            s.connected = false;
            s.last_error = None;
            s.outbox = outbox;
            s.joined = joined;
            s.members.iter_mut().for_each(|m| m.online = false);
        });
        if self.settings.lock().unwrap().relay_url.is_empty() {
            return;
        }
        let me = self.clone();
        *self.task.lock().unwrap() = Some(tauri::async_runtime::spawn(async move { me.run().await }));
    }

    /// Moves SMS written by the Kotlin receiver into the outbox. Runs for the app's lifetime.
    pub fn start_spool(self: &Arc<Self>) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut last_fix = std::time::Instant::now() - LOCATION_EVERY;
            loop {
                if me.settings.lock().unwrap().share_location && last_fix.elapsed() >= LOCATION_EVERY {
                    last_fix = std::time::Instant::now();
                    me.call_android("requestLocation");
                }
                me.drain_location();
                if me.drain_spool() > 0 {
                    me.set_status(|s| s.outbox = me.db.outbox_count());
                    me.flush();
                }
                tokio::time::sleep(SPOOL_EVERY).await;
            }
        });
    }

    fn drain_spool(&self) -> usize {
        let Ok(entries) = std::fs::read_dir(self.dir.join("sms_spool")) else { return 0 };
        // One source, many receivers: a copy per known member, each acked separately.
        let mut to: Vec<String> = self.status.lock().unwrap().members.iter().map(|m| m.device_id.clone()).collect();
        if to.is_empty() {
            to.push(String::new()); // nobody known yet: first member to ack takes it
        }
        let mut n = 0;
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("json") {
                continue; // skip partially written *.tmp files
            }
            if let Some(sms) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<SpooledSms>(&b).ok()) {
                let id = event_id();
                for r in &to {
                    let mut payload = json!({
                        "type": "event", "event_id": id, "event_type": "sms",
                        "sender": sms.sender, "body": mask_otp(&sms.body), "at": sms.at, "sim_label": sms.sim_label,
                    });
                    if !r.is_empty() {
                        payload["to"] = json!(r);
                    }
                    self.db.outbox_add(&id, r, &payload.to_string(), now_ms(), SMS_TTL_MS);
                }
                n += 1;
            }
            std::fs::remove_file(&path).ok();
        }
        n
    }

    fn call_android(&self, method: &str) {
        if let Some(f) = self.notifier.get() {
            f(method, None);
        }
    }

    /// Emergency signal to every member, with this phone's last known position (if any).
    /// Queued like SMS, so members that are offline get it when they reconnect.
    pub fn send_sos(&self) -> Result<usize, String> {
        let (me, name, share) = {
            let s = self.settings.lock().unwrap();
            (s.device_id.clone(), if s.name.is_empty() { s.device_id.clone() } else { s.name.clone() }, s.share_location)
        };
        let to: Vec<String> = self.status.lock().unwrap().members.iter().map(|m| m.device_id.clone()).collect();
        if to.is_empty() {
            return Err("Belum ada perangkat lain di grup".into());
        }
        // Position only with Berbagi Lokasi on (what the confirm sheet promises).
        let loc = if share { self.locations.lock().unwrap().get(&me).filter(|l| l["lat"].is_number()).cloned() } else { None };
        let id = event_id();
        for r in &to {
            let payload = json!({ "type": "event", "event_id": id, "event_type": "sos", "to": r, "name": name, "at": now_ms(), "loc": loc });
            self.db.outbox_add(&id, r, &payload.to_string(), now_ms(), SMS_TTL_MS);
        }
        self.set_status(|s| s.outbox = self.db.outbox_count());
        self.flush();
        self.call_android("requestLocation"); // a fresh fix follows if Berbagi Lokasi is on
        Ok(to.len())
    }

    /// Sends the fix the Kotlin side wrote to `loc.json` to every online member (live only:
    /// a stale position isn't worth queueing).
    fn drain_location(&self) {
        let path = self.dir.join("loc.json");
        let Ok(b) = std::fs::read(&path) else { return };
        std::fs::remove_file(&path).ok();
        let Ok(mut fix) = serde_json::from_slice::<Value>(&b) else { return };
        if !self.settings.lock().unwrap().share_location {
            return;
        }
        let me = self.settings.lock().unwrap().device_id.clone();
        self.store_location(&me, fix.clone());
        fix["type"] = json!("event");
        fix["event_type"] = json!("location");
        fix["event_id"] = json!(event_id());
        let _ = self.send(fix.to_string());
    }

    fn store_location(&self, device_id: &str, loc: Value) {
        let all = {
            let mut l = self.locations.lock().unwrap();
            l.insert(device_id.into(), loc.clone());
            Value::Object(l.clone())
        };
        std::fs::write(self.dir.join("locations.json"), all.to_string()).ok();
        self.emit("location", json!({ "device_id": device_id, "loc": loc }));
    }

    /// Turns location sharing on/off. On: ask Android for permission and a fresh fix.
    /// Off: tell the group so they show "Berbagi Lokasi Nonaktif".
    pub fn set_share_location(&self, on: bool) -> Result<(), String> {
        let mut s = self.settings.lock().unwrap().clone();
        s.share_location = on;
        self.write_settings(s)?;
        if on {
            self.call_android("ensureLocationPermission");
            self.call_android("requestLocation");
        } else {
            let _ = self.send(json!({"type": "event", "event_type": "location", "event_id": event_id(), "off": true, "at": now_ms()}).to_string());
        }
        Ok(())
    }

    /// Asks every member that shares its location for a fresh fix.
    pub fn request_locations(&self) -> Result<(), String> {
        self.send(json!({"type": "event", "event_type": "loc_req", "event_id": event_id()}).to_string())
    }

    /// Sends every pending outbox event. Safe to repeat: receivers dedupe by event_id.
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

    /// Asks the relay for a one-time invite code; returns the QR text for a new device.
    pub async fn invite(&self) -> Result<String, String> {
        let (tx, rx) = oneshot::channel();
        *self.invite_wait.lock().unwrap() = Some(tx);
        self.send(json!({"type": "invite"}).to_string())?;
        let code = tokio::time::timeout(Duration::from_secs(10), rx)
            .await
            .map_err(|_| "Relay tidak menjawab".to_string())?
            .map_err(|_| "Relay tidak menjawab".to_string())?;
        let url = self.settings.lock().unwrap().relay_url.clone();
        Ok(json!({ "t": "simrelay-join", "v": 2, "u": url, "k": code }).to_string())
    }

    /// Removes a device from the group (its token stops working). Own id = leave the group.
    pub fn remove_member(self: &Arc<Self>, device_id: &str) -> Result<(), String> {
        let sent = self.send(json!({"type": "remove", "device_id": device_id}).to_string());
        if device_id == self.settings.lock().unwrap().device_id {
            // Leaving works offline too: forget the token locally either way.
            let mut s = self.settings.lock().unwrap().clone();
            s.token.clear();
            self.write_settings(s)?;
            std::fs::remove_file(self.dir.join("members.json")).ok();
            self.set_status(|s| s.members.clear());
            // Give the socket a moment to deliver `remove`, otherwise the others only see us offline.
            let me = self.clone();
            let wait = if sent.is_ok() { Duration::from_millis(1500) } else { Duration::ZERO };
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(wait).await;
                me.restart();
            });
            return Ok(());
        }
        sent
    }

    /// Applies a scanned QR: the status-page join key, or a member's invite QR (URL + code).
    pub fn apply_qr(self: &Arc<Self>, text: &str) -> Result<&'static str, String> {
        let text = text.trim();
        let mut s = self.settings.lock().unwrap().clone();
        if is_relay_key(&text.to_ascii_lowercase()) {
            if s.relay_url.is_empty() {
                return Err("Isi URL relay dulu, lalu pindai QR kunci".into());
            }
            s.relay_key = text.to_ascii_lowercase();
        } else {
            let v: Value = serde_json::from_str(text).map_err(|_| "QR bukan kode SIMRelay".to_string())?;
            let (url, code) = (v["u"].as_str().unwrap_or(""), v["k"].as_str().unwrap_or(""));
            if v["t"] != "simrelay-join" || !is_relay_key(code) {
                return Err("QR bukan kode SIMRelay".into());
            }
            let url = normalize_url(url);
            validate_url(&url)?;
            s.relay_url = url;
            s.relay_key = code.into();
        }
        // The key is tried first; the old token stays as fallback if the key turns out stale.
        self.write_settings(s)?;
        self.restart();
        Ok("joining")
    }

    async fn run(self: Arc<Self>) {
        let mut backoff = 1u64;
        loop {
            let err = match self.connect_once().await {
                Ok(()) => {
                    backoff = 1;
                    "Koneksi terputus".to_string()
                }
                Err(e) => e,
            };
            *self.tx.lock().unwrap() = None;
            self.set_status(|s| {
                s.connected = false;
                s.last_error = Some(err.clone());
                s.members.iter_mut().for_each(|m| m.online = false);
            });
            let jitter = now_ms() % 1000;
            tokio::time::sleep(Duration::from_millis(backoff * 1000 + jitter)).await;
            backoff = (backoff * 2).min(60);
        }
    }

    async fn connect_once(&self) -> Result<(), String> {
        let Settings { relay_url, device_id, name, relay_key, token, .. } = self.settings.lock().unwrap().clone();
        let mut req = relay_url.as_str().into_client_request().map_err(|_| "URL tidak valid".to_string())?;
        let h = req.headers_mut();
        h.insert("x-device-id", device_id.parse().map_err(|_| "Device ID tidak valid")?);
        let joining = !relay_key.is_empty();
        if joining {
            h.insert("x-key", relay_key.parse().map_err(|_| "Kunci tidak valid")?);
        } else if !token.is_empty() {
            h.insert("x-token", token.parse().map_err(|_| "Token tidak valid")?);
        } else {
            return Err("Belum bergabung: pindai QR kunci atau undangan".into());
        }
        h.insert("x-device-name", uri_encode(&name).parse().unwrap());
        h.insert("x-public-key", self.public_key().parse().unwrap());

        let (ws, _) = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(req))
            .await
            .map_err(|_| "Timeout".to_string())?
            .map_err(|e| {
                if joining && matches!(&e, tungstenite::Error::Http(r) if r.status() == 401) {
                    // Stale/used key: forget it so the next attempt uses the token (if any).
                    let mut s = self.settings.lock().unwrap().clone();
                    s.relay_key.clear();
                    let _ = self.write_settings(s);
                } else if matches!(&e, tungstenite::Error::Http(r) if r.status() == 401) {
                    // Token rejected (removed from the group): forget membership so the UI asks for a QR.
                    let mut s = self.settings.lock().unwrap().clone();
                    s.token.clear();
                    let _ = self.write_settings(s);
                    std::fs::remove_file(self.dir.join("members.json")).ok();
                    self.set_status(|st| {
                        st.joined = false;
                        st.members.clear();
                    });
                }
                describe(e, !joining)
            })?;
        let (mut sink, mut stream) = ws.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        *self.tx.lock().unwrap() = Some(tx);
        self.set_status(|s| {
            s.connected = true;
            s.last_connected = Some(now_ms());
            s.last_error = None;
        });
        self.flush();

        let mut ping = tokio::time::interval(PING_EVERY);
        loop {
            tokio::select! {
                _ = ping.tick() => sink.send(Message::text("ping")).await.map_err(|e| describe(e, true))?,
                Some(out) = rx.recv() => sink.send(Message::text(out)).await.map_err(|e| describe(e, true))?,
                msg = tokio::time::timeout(READ_TIMEOUT, stream.next()) => match msg {
                    Err(_) => return Err("Tidak ada respons dari relay".into()),
                    Ok(Some(Ok(Message::Close(Some(f))))) if u16::from(f.code) == 4001 => {
                        return Err("Perangkat ini dikeluarkan dari grup".into())
                    }
                    Ok(None) | Ok(Some(Ok(Message::Close(_)))) => return Ok(()),
                    Ok(Some(Err(e))) => return Err(describe(e, true)),
                    Ok(Some(Ok(Message::Text(t)))) => self.on_message(t.as_str()),
                    Ok(Some(Ok(_))) => {}
                }
            }
        }
    }

    fn on_message(&self, text: &str) {
        if text == "pong" {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(text) else { return };
        match v["type"].as_str() {
            Some("welcome") => {
                // Joined: keep the token for reconnects, drop the one-shot join key.
                if let Some(t) = v["token"].as_str() {
                    let mut s = self.settings.lock().unwrap().clone();
                    s.token = t.into();
                    s.relay_key.clear();
                    let _ = self.write_settings(s);
                    self.set_status(|s| s.joined = true);
                }
            }
            Some("members") => {
                let members: Vec<Member> = serde_json::from_value(v["devices"].clone()).unwrap_or_default();
                std::fs::write(self.dir.join("members.json"), serde_json::to_vec(&members).unwrap()).ok();
                let any_online = members.iter().any(|m| m.online);
                let is_main = v["you_main"].as_bool().unwrap_or(false);
                self.set_status(|s| {
                    s.members = members;
                    s.is_main = is_main;
                });
                if any_online {
                    self.flush();
                }
            }
            Some("invite") => {
                if let (Some(code), Some(w)) = (v["code"].as_str(), self.invite_wait.lock().unwrap().take()) {
                    let _ = w.send(code.into());
                }
            }
            Some("ack") => {
                if let Some(id) = v["event_id"].as_str() {
                    self.db.outbox_remove(id, v["from"].as_str().unwrap_or(""));
                    self.set_status(|s| s.outbox = self.db.outbox_count());
                }
            }
            Some("event") => self.on_event(&v),
            _ => {}
        }
        self.emit("relay-message", v);
    }

    fn on_event(&self, v: &Value) {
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
                self.emit("inbox-new", &item);
                // PRD §6: the notification shows an event label only, never the sender or body.
                self.call_android("notifySms");
            }
        } else if v["event_type"] == "sos" {
            // Kept in the inbox (dedupe + history) and shown as an urgent notification.
            let name = v["name"].as_str().unwrap_or("Keluarga");
            let at = v["at"].as_u64().unwrap_or_else(now_ms);
            let place = match (v["loc"]["lat"].as_f64(), v["loc"]["lon"].as_f64()) {
                (Some(lat), Some(lon)) => format!(
                    "Lokasi terakhir (±{} m): https://maps.google.com/?q={lat:.6},{lon:.6}",
                    v["loc"]["acc"].as_f64().unwrap_or(0.0).round()
                ),
                _ => "Lokasi tidak tersedia (Berbagi Lokasi belum aktif di HP pengirim).".into(),
            };
            let item = InboxItem {
                event_id: id.into(),
                sender: format!("SOS · {name}"),
                body: format!("{name} mengirim sinyal darurat. {place}"),
                sim_label: "SOS".into(),
                at,
                read: false,
            };
            if self.db.inbox_add(&item, now_ms()) {
                if let (Some(from), true) = (v["from"].as_str(), v["loc"]["lat"].is_number()) {
                    self.store_location(from, v["loc"].clone()); // shows up on the Lokasi map
                }
                self.emit("inbox-new", &item);
                if let Some(f) = self.notifier.get() {
                    f("notifySos", Some(name));
                }
            }
        } else if v["event_type"] == "location" {
            if let Some(from) = v["from"].as_str() {
                let loc = if v["off"] == true {
                    json!({ "off": true, "at": v["at"].as_u64().unwrap_or_else(now_ms) })
                } else {
                    json!({ "lat": v["lat"], "lon": v["lon"], "acc": v["acc"], "at": v["at"] })
                };
                self.store_location(from, loc);
            }
            return; // live data, nothing queued to ack
        } else if v["event_type"] == "loc_req" {
            if self.settings.lock().unwrap().share_location {
                self.call_android("requestLocation");
            } else if let Some(from) = v["from"].as_str() {
                let _ = self.send(json!({"type": "event", "event_type": "location", "event_id": event_id(), "off": true, "at": now_ms(), "to": from}).to_string());
            }
            return;
        }
        // Ack every delivery, including duplicates, so the sender can clear its outbox copy.
        if let Some(from) = v["from"].as_str() {
            let _ = self.send(json!({"type": "ack", "event_id": id, "to": from}).to_string());
        }
    }

    fn set_status(&self, f: impl FnOnce(&mut Status)) {
        let s = {
            let mut s = self.status.lock().unwrap();
            f(&mut s);
            s.clone()
        };
        self.emit("relay-status", s);
    }
}

fn is_relay_key(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Percent-encodes everything but unreserved ASCII (header values must be ASCII).
fn uri_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Accepts what people paste: `https://x.workers.dev/`, a bare host, or the full `wss://…/v1/ws`.
pub fn normalize_url(url: &str) -> String {
    let url = url.trim();
    let url = if let Some(r) = url.strip_prefix("https://") { format!("wss://{r}") }
        else if let Some(r) = url.strip_prefix("http://") { format!("ws://{r}") }
        else if url.contains("://") || url.is_empty() { url.to_string() }
        else { format!("wss://{url}") };
    let (scheme, rest) = url.split_once("://").unwrap_or(("", &url));
    if !rest.is_empty() && !rest.trim_end_matches('/').contains('/') {
        return format!("{scheme}://{}/v1/ws", rest.trim_end_matches('/'));
    }
    url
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

fn describe(e: tungstenite::Error, had_token: bool) -> String {
    match e {
        tungstenite::Error::Http(r) if r.status() == 401 && had_token => "401: perangkat tidak lagi terdaftar, pindai QR untuk bergabung lagi".into(),
        tungstenite::Error::Http(r) if r.status() == 401 => "401: kunci kedaluwarsa, pindai QR yang baru".into(),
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
    use super::{mask_otp, normalize_url};

    #[test]
    fn normalizes_pasted_urls() {
        let w = "wss://simrelay.a.workers.dev/v1/ws";
        for u in ["https://simrelay.a.workers.dev/", "https://simrelay.a.workers.dev", "simrelay.a.workers.dev", w, " wss://simrelay.a.workers.dev/ "] {
            assert_eq!(normalize_url(u), w, "{u}");
        }
        assert_eq!(normalize_url("http://10.0.2.2:8787"), "ws://10.0.2.2:8787/v1/ws");
        assert_eq!(normalize_url(""), "");
    }

    #[test]
    fn masks_only_otp_like_messages() {
        assert_eq!(mask_otp("OTP: 482913 untuk verifikasi. Berlaku 5 menit."), "OTP: ****** untuk verifikasi. Berlaku 5 menit.");
        assert_eq!(mask_otp("Kode 1234, jangan bagikan"), "Kode ******, jangan bagikan");
        assert_eq!(mask_otp("Paket 10 GB aktif sampai 2026"), "Paket 10 GB aktif sampai 2026");
        assert_eq!(mask_otp("Your code is A1234B"), "Your code is A1234B");
        assert_eq!(mask_otp("Kode 123 456789012"), "Kode 123 456789012");
    }
}
