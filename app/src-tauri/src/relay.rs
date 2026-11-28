//! WebSocket client for the SIMRelay Worker (one family group, any number of devices).
//! URL and device id come from user settings (never hardcoded). A device joins once with a
//! join key (status-page QR or a member's invite QR) and reconnects with the token it got back.
//! Outgoing events live in the SQLite outbox, one row per recipient, until that recipient acks.

use crate::crypto;
use crate::db::{Db, InboxItem, ALERT_TTL_MS, SMS_TTL_MS};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use futures_util::{SinkExt, StreamExt};
use p256::ecdsa::SigningKey;
use p256::pkcs8::EncodePublicKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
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
/// PRD §9: a member offline longer than this gets one local alert (and one when back).
const MISSING_AFTER_MS: u64 = 45 * 60 * 1000;
/// Device status (battery, network) is re-sent at least this often, or on a real change.
const STATUS_EVERY_MS: u64 = 15 * 60 * 1000;
/// PRD §9 geofencing: one alert per member and place within this window.
const GEO_COOLDOWN_MS: u64 = 10 * 60 * 1000;

fn default_loc_every() -> u32 {
    60 // PRD §9: default check-in interval 60 minutes
}
fn yes() -> bool {
    true
}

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
    /// Check-in interval in minutes (15–120) while sharing.
    #[serde(default = "default_loc_every")]
    pub loc_every_min: u32,
    /// Share battery + network status with the group (PRD consent `battery_health`/`device_status`).
    #[serde(default = "yes")]
    pub share_status: bool,
    /// "Jeda": nothing is shared (SMS, location, status) until resumed. SOS still works.
    #[serde(default)]
    pub paused: bool,
    /// Left the group while offline: tell the relay (`remove` self) on the next connect.
    #[serde(default)]
    pub leaving: bool,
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
    /// Set locally: fingerprint of the pinned key, and whether the relay now reports another key
    /// (then nothing is exchanged with that device until it is removed and invited again).
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub key_changed: bool,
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
    /// Fingerprint of this device's key, to compare with what the others show.
    pub fingerprint: String,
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
    /// Trust on first use: device_id -> public key first seen for it (`pins.json`).
    pins: Mutex<HashMap<String, String>>,
    /// Last device status per member, own one included: `{batt, charging, net, signal, sim, at}`.
    pub statuses: Mutex<serde_json::Map<String, Value>>,
    /// Small local state (`alerts.json`): battery threshold already alerted, members already
    /// reported missing, last geofence state + alert time per "member|place".
    alerts: Mutex<Alerts>,
    /// Places for geofence alerts (`places.json`): `[{id, name, lat, lon, r}]`.
    pub places: Mutex<Vec<Value>>,
    last_status_sent: Mutex<(u64, String)>,
}

#[derive(Serialize, Deserialize, Default)]
struct Alerts {
    #[serde(default)]
    batt: u8,
    #[serde(default)]
    missing: HashSet<String>,
    #[serde(default)]
    geo: HashMap<String, (bool, u64)>,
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
        let fingerprint = crypto::fingerprint(&B64.encode(key.verifying_key().to_public_key_der().unwrap().as_bytes()));
        let status = Status { outbox: db.outbox_count(), joined: !settings.token.is_empty(), members, fingerprint, ..Default::default() };
        let (pins, statuses, alerts, places) =
            (read_json(&dir, "pins.json"), read_json(&dir, "statuses.json"), read_json(&dir, "alerts.json"), read_json(&dir, "places.json"));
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
            pins: Mutex::new(pins),
            statuses: Mutex::new(statuses),
            alerts: Mutex::new(alerts),
            places: Mutex::new(places),
            last_status_sent: Mutex::new((0, String::new())),
        })
    }

    fn write_json<T: Serialize>(&self, file: &str, v: &T) {
        std::fs::write(self.dir.join(file), serde_json::to_vec(v).unwrap()).ok();
    }

    /// Drops everything that belongs to the current group (members, main flag, key pins,
    /// other members' status/location, alert state) so a new group starts clean.
    fn forget_group(&self) {
        let me = self.settings.lock().unwrap().device_id.clone();
        std::fs::remove_file(self.dir.join("members.json")).ok();
        self.pins.lock().unwrap().clear();
        std::fs::remove_file(self.dir.join("pins.json")).ok();
        {
            let mut m = self.statuses.lock().unwrap();
            m.retain(|k, _| k == &me);
            self.write_json("statuses.json", &*m);
        }
        {
            let mut l = self.locations.lock().unwrap();
            l.retain(|k, _| k == &me);
            self.write_json("locations.json", &*l);
        }
        {
            let mut a = self.alerts.lock().unwrap();
            a.missing.clear();
            a.geo.clear();
            self.write_json("alerts.json", &*a);
        }
        self.set_status(|st| {
            st.members.clear();
            st.is_main = false;
        });
        self.emit("group-reset", json!({}));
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
            s.leaving = false;
            self.forget_group();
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
        let joined = { let s = self.settings.lock().unwrap(); !s.token.is_empty() && !s.leaving };
        let outbox = self.db.outbox_count();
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
            let (mut last_fix, mut tick) = (0u64, 0u64);
            loop {
                let (share, every) = {
                    let s = me.settings.lock().unwrap();
                    (s.share_location && !s.paused, u64::from(s.loc_every_min.clamp(15, 120)) * 60_000)
                };
                if share && now_ms().saturating_sub(last_fix) >= every {
                    last_fix = now_ms(); // scheduled check-in (PRD F09)
                    me.call_android("requestLocation");
                }
                if tick % 30 == 0 {
                    me.call_android("writeStatus"); // Android: battery/network -> dev.json, every minute
                    #[cfg(target_os = "linux")]
                    if let Some(st) = linux_status() {
                        std::fs::write(me.dir.join("dev.json"), st.to_string()).ok(); // desktop: same path
                    }
                    me.check_missing();
                }
                tick += 1;
                me.drain_location();
                me.drain_status();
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
            let paused = self.settings.lock().unwrap().paused;
            if let Some(sms) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<SpooledSms>(&b).ok()).filter(|_| !paused) {
                let id = event_id();
                self.db.sent_add(&id, &sms.sender, &sms.body, sms.at);
                for r in &to {
                    let mut payload = json!({
                        "type": "event", "event_id": id, "event_type": "sms",
                        "sender": sms.sender, "body": sms.body, "at": sms.at, "sim_label": sms.sim_label,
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

    fn my_name(&self) -> String {
        let s = self.settings.lock().unwrap();
        if s.name.is_empty() { s.device_id.clone() } else { s.name.clone() }
    }

    fn member_name(&self, id: &str) -> String {
        let st = self.status.lock().unwrap();
        st.members.iter().find(|m| m.device_id == id).map(|m| if m.name.is_empty() { m.device_id.clone() } else { m.name.clone() }).unwrap_or_else(|| id.into())
    }

    /// Changes one setting and saves it.
    pub fn update_settings(&self, f: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut s = self.settings.lock().unwrap().clone();
        f(&mut s);
        self.write_settings(s)
    }

    pub fn call_android_pub(&self, method: &str) {
        self.call_android(method);
    }

    /// Something to show in Aktivitas (+ a notification): missing member, place, battery…
    fn local_alert(&self, label: &str, title: &str, body: &str, at: u64, id: &str) {
        let item = InboxItem { event_id: id.into(), sender: title.into(), body: body.into(), sim_label: label.into(), at, read: false };
        if self.db.inbox_add(&item, now_ms()) {
            self.emit("inbox-new", &item);
            if let Some(f) = self.notifier.get() {
                f("notifyAlert", Some(title)); // PRD §6: a label only, no coordinates
            }
        }
    }

    /// Battery/network written by the Kotlin side (`dev.json`): kept for our own screen, sent
    /// to the group on a real change or every 15 minutes (consent: share_status).
    fn drain_status(&self) {
        let path = self.dir.join("dev.json");
        let Ok(b) = std::fs::read(&path) else { return };
        std::fs::remove_file(&path).ok();
        let Ok(mut st) = serde_json::from_slice::<Value>(&b) else { return };
        st["sim"] = self.target_sim_state();
        let (me, share) = {
            let s = self.settings.lock().unwrap();
            (s.device_id.clone(), s.share_status && !s.paused)
        };
        self.store_status(&me, st.clone());
        self.check_battery(&st, share);
        if !share {
            return;
        }
        let key = format!("{}|{}|{}|{}|{}", st["batt"].as_u64().unwrap_or(0) / 5, st["charging"], st["net"], st["signal"], st["sim"]);
        let mut last = self.last_status_sent.lock().unwrap();
        if last.1 == key && now_ms().saturating_sub(last.0) < STATUS_EVERY_MS {
            return;
        }
        st["event_type"] = json!("status");
        if self.send_live(None, st).is_ok() {
            *last = (now_ms(), key);
        }
    }

    /// `true` every target SIM present, `false` one is gone (swapped/removed: its SMS stop),
    /// `null` no target chosen or SIM list unknown.
    fn target_sim_state(&self) -> Value {
        let targets = target_sims(&self.dir);
        let sims: Value = read_json(&self.dir, "sims.json");
        if targets.is_empty() || sims["permission"] != true {
            return Value::Null;
        }
        let present = |t: i64| sims["sims"].as_array().is_some_and(|a| a.iter().any(|x| x["sub_id"].as_i64() == Some(t)));
        json!(targets.iter().all(|&t| present(t)))
    }

    fn store_status(&self, device_id: &str, st: Value) {
        let all = {
            let mut m = self.statuses.lock().unwrap();
            m.insert(device_id.into(), st.clone());
            Value::Object(m.clone())
        };
        self.write_json("statuses.json", &all);
        self.emit("dev-status", json!({ "device_id": device_id, "status": st }));
    }

    /// PRD F11: one alert per threshold (20%, 10%) per discharge cycle; re-armed above 30%.
    fn check_battery(&self, st: &Value, share: bool) {
        let Some(b) = st["batt"].as_u64() else { return };
        let charging = st["charging"].as_bool().unwrap_or(false);
        let mut a = self.alerts.lock().unwrap();
        let hit = if b > 30 {
            a.batt = 0;
            None
        } else if charging {
            None
        } else if b <= 10 && a.batt != 10 {
            Some(10)
        } else if b <= 20 && a.batt == 0 {
            Some(20)
        } else {
            None
        };
        let Some(t) = hit else {
            self.write_json("alerts.json", &*a);
            return;
        };
        a.batt = t;
        self.write_json("alerts.json", &*a);
        drop(a);
        let to: Vec<String> = self.status.lock().unwrap().members.iter().map(|m| m.device_id.clone()).collect();
        if !share || to.is_empty() {
            return;
        }
        let (id, name) = (event_id(), self.my_name());
        for r in &to {
            let payload = json!({ "type": "event", "event_id": id, "event_type": "battery", "name": name, "level": b, "at": now_ms() });
            self.db.outbox_add(&id, r, &payload.to_string(), now_ms(), ALERT_TTL_MS);
        }
        self.set_status(|s| s.outbox = self.db.outbox_count());
        self.flush();
    }

    /// PRD F13, counted on this phone: a member offline > 45 min gets one alert, and one when back.
    /// Only while we are connected ourselves (else everyone just looks offline).
    fn check_missing(&self) {
        let st = self.status.lock().unwrap().clone();
        if !st.connected || st.last_connected.is_none_or(|t| now_ms().saturating_sub(t) < 30_000) {
            return;
        }
        let mut a = self.alerts.lock().unwrap();
        let before = a.missing.clone();
        for m in &st.members {
            let name = if m.name.is_empty() { &m.device_id } else { &m.name };
            if !m.online && m.seen_at > 0 && now_ms().saturating_sub(m.seen_at) > MISSING_AFTER_MS && a.missing.insert(m.device_id.clone()) {
                self.local_alert("Sistem", &format!("{name} offline"), &format!("{name} tidak terhubung ke relay lebih dari 45 menit."), now_ms(), &event_id());
            } else if m.online && a.missing.remove(&m.device_id) {
                self.local_alert("Sistem", &format!("{name} online lagi"), &format!("{name} kembali terhubung."), now_ms(), &event_id());
            }
        }
        a.missing.retain(|id| st.members.iter().any(|m| &m.device_id == id));
        if a.missing != before {
            self.write_json("alerts.json", &*a);
        }
    }

    /// PRD F14 (computed on this phone from members' check-ins): entering/leaving a saved place,
    /// with a cooldown so a fix jumping at the edge doesn't flood alerts.
    fn check_places(&self, who: &str, loc: &Value) {
        let (Some(lat), Some(lon)) = (loc["lat"].as_f64(), loc["lon"].as_f64()) else { return };
        let acc = loc["acc"].as_f64().unwrap_or(0.0);
        let places = self.places.lock().unwrap().clone();
        let name = self.member_name(who);
        let mut a = self.alerts.lock().unwrap();
        for p in &places {
            let (Some(pid), Some(plat), Some(plon)) = (p["id"].as_str(), p["lat"].as_f64(), p["lon"].as_f64()) else { continue };
            let r = p["r"].as_f64().unwrap_or(250.0);
            if acc > r {
                continue; // too vague to tell in from out
            }
            let inside = distance_m(lat, lon, plat, plon) <= r;
            let key = format!("{who}|{pid}");
            match a.geo.get(&key).copied() {
                None => {
                    a.geo.insert(key, (inside, 0)); // first fix: just remember, no alert
                }
                Some((was, last)) if was != inside => {
                    let alert = now_ms().saturating_sub(last) >= GEO_COOLDOWN_MS;
                    a.geo.insert(key, (inside, if alert { now_ms() } else { last }));
                    if alert {
                        let pname = p["name"].as_str().unwrap_or("tempat");
                        let what = if inside { format!("{name} tiba di {pname}") } else { format!("{name} meninggalkan {pname}") };
                        self.local_alert("Tempat", &what, &format!("{what}."), loc["at"].as_u64().unwrap_or_else(now_ms), &event_id());
                    }
                }
                _ => {}
            }
        }
        self.write_json("alerts.json", &*a);
    }

    pub fn add_place(&self, name: &str, lat: f64, lon: f64) -> Result<Value, String> {
        let name: String = name.trim().chars().take(40).collect();
        if name.is_empty() {
            return Err("Isi nama tempat".into());
        }
        let p = json!({ "id": hex(4), "name": name, "lat": lat, "lon": lon, "r": 250 });
        let mut places = self.places.lock().unwrap();
        places.push(p.clone());
        self.write_json("places.json", &*places);
        Ok(p)
    }

    pub fn remove_place(&self, id: &str) {
        let mut places = self.places.lock().unwrap();
        places.retain(|p| p["id"] != id);
        self.write_json("places.json", &*places);
        let suffix = format!("|{id}");
        self.alerts.lock().unwrap().geo.retain(|k, _| !k.ends_with(&suffix));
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
        let (me, share) = {
            let s = self.settings.lock().unwrap();
            (s.device_id.clone(), s.share_location && !s.paused)
        };
        self.store_location(&me, fix.clone()); // own pin on the map, even when not shared
        if !share {
            return;
        }
        fix["event_type"] = json!("location");
        let _ = self.send_live(None, fix);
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
            let _ = self.send_live(None, json!({"event_type": "location", "off": true, "at": now_ms()}));
        }
        Ok(())
    }

    /// Asks every member that shares its location for a fresh fix.
    /// Fresh fix for this phone (shown locally; sent only if sharing) + asks members for theirs.
    pub fn request_locations(&self) -> Result<(), String> {
        self.call_android("locateMe");
        self.send_live(None, json!({"event_type": "loc_req"}))
    }

    /// Sends every pending outbox event, encrypted per recipient. Safe to repeat: receivers
    /// dedupe by event_id. A copy for "" (queued before any member was known) goes to everyone.
    pub fn flush(&self) {
        if self.tx.lock().unwrap().is_none() {
            return;
        }
        let all: Vec<String> = self.status.lock().unwrap().members.iter().map(|m| m.device_id.clone()).collect();
        for (r, p) in self.db.outbox_pending(now_ms()) {
            let Ok(v) = serde_json::from_str::<Value>(&p) else { continue };
            let targets = if r.is_empty() { all.clone() } else { vec![r] };
            for t in targets {
                let _ = self.send_sealed(&t, &v);
            }
        }
    }

    /// Pinned key of a member, unless the relay now reports a different one.
    fn peer_key(&self, id: &str) -> Option<String> {
        if self.status.lock().unwrap().members.iter().any(|m| m.device_id == id && m.key_changed) {
            return None;
        }
        self.pins.lock().unwrap().get(id).cloned()
    }

    /// E2EE envelope: the relay sees only `type`, `event_id`, `to` and the ciphertext `c`.
    fn send_sealed(&self, to: &str, inner: &Value) -> Result<(), String> {
        let id = inner["event_id"].as_str().map(String::from).unwrap_or_else(event_id);
        let me = self.settings.lock().unwrap().device_id.clone();
        let pk = self.peer_key(to).ok_or("Kunci perangkat belum diketahui")?;
        let c = crypto::seal(&self.key, &pk, &format!("{id}|{me}|{to}"), inner.to_string().as_bytes()).ok_or("Enkripsi gagal")?;
        self.send(json!({ "type": "event", "event_id": id, "to": to, "c": c }).to_string())
    }

    /// Live data (not queued): to one device, or to every member online right now.
    pub fn send_live(&self, to: Option<&str>, mut inner: Value) -> Result<(), String> {
        if self.tx.lock().unwrap().is_none() {
            return Err("Belum terhubung".into());
        }
        if inner["event_id"].is_null() {
            inner["event_id"] = json!(event_id());
        }
        inner["type"] = json!("event");
        let targets: Vec<String> = match to {
            Some(t) => vec![t.into()],
            None => self.status.lock().unwrap().members.iter().filter(|m| m.online).map(|m| m.device_id.clone()).collect(),
        };
        for t in targets {
            let _ = self.send_sealed(&t, &inner);
        }
        Ok(())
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
            // Offline: keep the token so the next connect can tell the relay, then drop it.
            let mut s = self.settings.lock().unwrap().clone();
            if sent.is_ok() {
                s.token.clear();
            } else {
                s.leaving = true;
            }
            s.relay_key.clear();
            self.write_settings(s)?;
            self.forget_group();
            self.set_status(|st| st.joined = false);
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
            if url != s.relay_url {
                // Another relay = another group: the old token and members don't apply there.
                s.token.clear();
                s.leaving = false;
                self.forget_group();
            }
            s.relay_url = url;
            s.relay_key = code.into();
        }
        // Every scan joins a (possibly new) group: leave the current one on the relay first
        // (pending leave runs with the old token, then the key is used), so no ghost stays behind.
        if !s.token.is_empty() {
            s.leaving = true;
            self.forget_group();
        }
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
        let Settings { relay_url, device_id, name, relay_key, token, leaving, .. } = self.settings.lock().unwrap().clone();
        let mut req = relay_url.as_str().into_client_request().map_err(|_| "URL tidak valid".to_string())?;
        let h = req.headers_mut();
        h.insert("x-device-id", device_id.parse().map_err(|_| "Device ID tidak valid")?);
        // A pending leave goes first, with the old token; the new key is used right after.
        let joining = !relay_key.is_empty() && !leaving;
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
                    s.leaving = false;
                    let _ = self.write_settings(s);
                    self.forget_group();
                    self.set_status(|st| st.joined = false);
                }
                describe(e, !joining)
            })?;
        let (mut sink, mut stream) = ws.split();
        if leaving {
            sink.send(Message::text(json!({"type": "remove", "device_id": device_id}).to_string()))
                .await
                .map_err(|e| describe(e, true))?;
            tokio::time::sleep(Duration::from_millis(800)).await;
            let mut s = self.settings.lock().unwrap().clone();
            s.token.clear();
            s.leaving = false;
            let _ = self.write_settings(s);
            return Ok(());
        }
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
                        let mut s = self.settings.lock().unwrap().clone();
                        s.token.clear();
                        s.leaving = false;
                        let _ = self.write_settings(s);
                        self.forget_group();
                        self.set_status(|st| st.joined = false);
                        return Err("Perangkat ini dikeluarkan dari grup".into());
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
                let mut members: Vec<Member> = serde_json::from_value(v["devices"].clone()).unwrap_or_default();
                {
                    // Trust on first use; a later different key is flagged, never silently accepted.
                    let mut pins = self.pins.lock().unwrap();
                    pins.retain(|id, _| members.iter().any(|m| &m.device_id == id));
                    for m in members.iter_mut().filter(|m| !m.public_key.is_empty()) {
                        let pinned = pins.entry(m.device_id.clone()).or_insert_with(|| m.public_key.clone()).clone();
                        m.key_changed = pinned != m.public_key;
                        m.fingerprint = crypto::fingerprint(&pinned);
                    }
                    self.write_json("pins.json", &*pins);
                }
                std::fs::write(self.dir.join("members.json"), serde_json::to_vec(&members).unwrap()).ok();
                let any_online = members.iter().any(|m| m.online);
                let is_main = v["you_main"].as_bool().unwrap_or(false);
                self.set_status(|s| {
                    s.members = members;
                    s.is_main = is_main;
                });
                if any_online {
                    self.flush();
                    self.last_status_sent.lock().unwrap().0 = 0; // newcomers get our status right away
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
            Some("event") => {
                // Only E2EE events from a member with a pinned key; anything else is dropped
                // (not acked), so a forged or unreadable event never reaches the inbox.
                let me = self.settings.lock().unwrap().device_id.clone();
                let (Some(id), Some(from), Some(c)) = (v["event_id"].as_str(), v["from"].as_str(), v["c"].as_str()) else { return };
                let Some(pk) = self.peer_key(from) else { return };
                let Some(plain) = crypto::open(&self.key, &pk, &format!("{id}|{from}|{me}"), c) else { return };
                let Ok(mut inner) = serde_json::from_slice::<Value>(&plain) else { return };
                inner["event_id"] = json!(id);
                inner["from"] = json!(from);
                inner["type"] = json!("event");
                self.on_event(&inner);
                self.emit("relay-message", inner);
                return;
            }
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
        } else if v["event_type"] == "battery" {
            let name = v["name"].as_str().unwrap_or("Keluarga");
            let level = v["level"].as_u64().unwrap_or(0);
            let title = format!("Baterai {name} {level}%");
            self.local_alert("Baterai", &title, &format!("Baterai {name} tinggal {level}%. Ingatkan untuk mengisi daya."), v["at"].as_u64().unwrap_or_else(now_ms), id);
        } else if v["event_type"] == "status" {
            if let Some(from) = v["from"].as_str() {
                let mut st = v.clone();
                for k in ["type", "event_type", "event_id", "from", "to"] {
                    st.as_object_mut().map(|o| o.remove(k));
                }
                self.store_status(from, st);
            }
            return; // live data
        } else if v["event_type"] == "location" {
            if let Some(from) = v["from"].as_str() {
                let loc = if v["off"] == true {
                    json!({ "off": true, "at": v["at"].as_u64().unwrap_or_else(now_ms) })
                } else {
                    json!({ "lat": v["lat"], "lon": v["lon"], "acc": v["acc"], "at": v["at"] })
                };
                self.check_places(from, &loc);
                self.store_location(from, loc);
            }
            return; // live data, nothing queued to ack
        } else if v["event_type"] == "loc_req" {
            let share = { let s = self.settings.lock().unwrap(); s.share_location && !s.paused };
            if share {
                self.call_android("requestLocation");
            } else if let Some(from) = v["from"].as_str() {
                let _ = self.send_live(Some(from), json!({"event_type": "location", "off": true, "at": now_ms()}));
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

/// Desktop (Linux) battery + network for the group: `/sys/class/power_supply` (laptop battery,
/// mains online = charging), physical interfaces in `/sys/class/net`, Wi-Fi quality from
/// `/proc/net/wireless` (0–70) as a 0–4 level. A desktop without a battery reports no `batt`.
#[cfg(target_os = "linux")]
fn linux_status() -> Option<Value> {
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).map(|s| s.trim().to_string()).unwrap_or_default();
    let mut st = json!({ "at": now_ms(), "net": "none" });
    let mut charging = false;
    for e in std::fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let d = e.path();
        match read(d.join("type")).as_str() {
            "Battery" if st["batt"].is_null() => {
                if let Ok(c) = read(d.join("capacity")).parse::<u64>() {
                    st["batt"] = json!(c);
                }
                charging |= read(d.join("status")) == "Charging";
            }
            "Mains" => charging |= read(d.join("online")) == "1",
            _ => {}
        }
    }
    st["charging"] = json!(charging);
    let mut wifi = None;
    for e in std::fs::read_dir("/sys/class/net").ok()?.flatten() {
        let d = e.path();
        if !d.join("device").exists() || read(d.join("operstate")) != "up" {
            continue; // virtual (docker, bridges, VPN) or down
        }
        if d.join("wireless").exists() {
            wifi = Some(e.file_name().to_string_lossy().to_string());
        } else if st["net"] == "none" {
            st["net"] = json!("other"); // wired
        }
    }
    if let Some(ifc) = wifi {
        st["net"] = json!("wifi");
        let q = read("/proc/net/wireless".into())
            .lines()
            .find(|l| l.trim_start().starts_with(&format!("{ifc}:")))
            .and_then(|l| l.split_whitespace().nth(2).and_then(|q| q.trim_end_matches('.').parse::<f64>().ok()));
        if let Some(q) = q {
            st["signal"] = json!(((q / 70.0) * 4.0).round().clamp(0.0, 4.0) as u64);
        }
    }
    Some(st)
}

/// Forwarded SIMs from `sms_target.json` (`{"sub_ids":[…]}`, or the older `{"sub_id":n}`).
pub fn target_sims(dir: &std::path::Path) -> Vec<i64> {
    let t: Value = read_json(dir, "sms_target.json");
    match t["sub_ids"].as_array() {
        Some(a) => a.iter().filter_map(Value::as_i64).collect(),
        None => t["sub_id"].as_i64().into_iter().collect(),
    }
}

/// Great-circle distance in metres.
pub fn distance_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let (dp, dl) = ((lat2 - lat1).to_radians(), (lon2 - lon1).to_radians());
    let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    6_371_000.0 * 2.0 * h.sqrt().asin()
}

fn read_json<T: serde::de::DeserializeOwned + Default>(dir: &std::path::Path, file: &str) -> T {
    std::fs::read(dir.join(file)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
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
    use super::{distance_m, normalize_url};

    /// Two devices against a local relay (`wrangler dev`): join, invite, forward an SMS, check
    /// it arrives decrypted and the sender's copy is acked. Run with
    /// `SIMRELAY_TEST_URL=ws://127.0.0.1:8799/v1/ws SIMRELAY_TEST_KEY=<page key> cargo test -- --ignored e2e`.
    #[test]
    #[ignore]
    fn e2e_two_devices() {
        use super::Relay;
        let (url, key) = (std::env::var("SIMRELAY_TEST_URL").unwrap(), std::env::var("SIMRELAY_TEST_KEY").unwrap());
        let tmp = std::env::temp_dir().join(format!("simrelay-e2e-{}", super::hex(4)));
        let rt = tokio::runtime::Runtime::new().unwrap();
        tauri::async_runtime::set(rt.handle().clone());
        let _ = rustls::crypto::ring::default_provider().install_default();
        let wait = |what: &str, f: &dyn Fn() -> bool| {
            for _ in 0..100 {
                if f() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            panic!("timeout: {what}");
        };
        let a = Relay::load(tmp.join("a"));
        a.save(&url, "dev-a", "A").unwrap();
        a.apply_qr(&key).unwrap();
        a.start_spool();
        wait("A joined", &|| a.status.lock().unwrap().connected && a.status.lock().unwrap().joined);
        let qr = rt.block_on(a.invite()).unwrap();
        let b = Relay::load(tmp.join("b"));
        b.save(&url, "dev-b", "B").unwrap();
        b.apply_qr(&qr).unwrap();
        b.start_spool();
        wait("B sees A", &|| b.status.lock().unwrap().members.iter().any(|m| m.device_id == "dev-a" && m.online && !m.fingerprint.is_empty()));
        wait("A sees B", &|| a.status.lock().unwrap().members.iter().any(|m| m.device_id == "dev-b" && m.online));
        std::fs::write(tmp.join("b/sms_spool/1.json"), r#"{"sender":"BANK","body":"Kode OTP 123456","at":1,"sim_label":"SIM 1"}"#).unwrap();
        wait("A got SMS", &|| a.db.inbox_list().iter().any(|i| i.sender == "BANK" && i.body == "Kode OTP 123456"));
        wait("B acked", &|| b.db.outbox_count() == 0 && b.db.sent_list().first().is_some_and(|s| s["status"] == "delivered"));
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_status_reads_something() {
        let st = super::linux_status().unwrap();
        assert!(st["net"].is_string() && st["charging"].is_boolean(), "{st}");
        eprintln!("{st}");
    }

    #[test]
    fn distance_is_sane() {
        let d = distance_m(-6.2, 106.8, -6.2, 106.81); // ~1.1 km
        assert!((d - 1105.0).abs() < 20.0, "{d}");
    }

    #[test]
    fn normalizes_pasted_urls() {
        let w = "wss://simrelay.a.workers.dev/v1/ws";
        for u in ["https://simrelay.a.workers.dev/", "https://simrelay.a.workers.dev", "simrelay.a.workers.dev", w, " wss://simrelay.a.workers.dev/ "] {
            assert_eq!(normalize_url(u), w, "{u}");
        }
        assert_eq!(normalize_url("http://10.0.2.2:8787"), "ws://10.0.2.2:8787/v1/ws");
        assert_eq!(normalize_url(""), "");
    }
}
