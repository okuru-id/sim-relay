#[cfg(target_os = "android")]
mod android;
mod db;
mod relay;

use db::InboxItem;
use relay::{Relay, Status};
use serde::Serialize;
use serde_json::Value;
use std::{sync::Arc, time::Duration};
use tauri::{Manager, State};

type R<'a> = State<'a, Arc<Relay>>;

#[derive(Serialize)]
struct SettingsView {
    relay_url: String,
    device_id: String,
    name: String,
    public_key: String,
    share_location: bool,
}

#[tauri::command]
fn get_settings(relay: R) -> SettingsView {
    let s = relay.settings.lock().unwrap().clone();
    SettingsView { relay_url: s.relay_url, device_id: s.device_id, name: s.name, public_key: relay.public_key(), share_location: s.share_location }
}

#[tauri::command]
fn set_share_location(relay: R, on: bool) -> Result<(), String> {
    relay.set_share_location(on)
}

/// Sends SOS to every member; returns how many devices it was queued for.
#[tauri::command]
fn send_sos(relay: R) -> Result<usize, String> {
    relay.send_sos()
}

#[tauri::command]
fn request_locations(relay: R) -> Result<(), String> {
    relay.request_locations()
}

/// Last known location per member (`{lat, lon, acc, at}` or `{off, at}`), own one included.
#[tauri::command]
fn get_locations(relay: R) -> Value {
    Value::Object(relay.locations.lock().unwrap().clone())
}

#[tauri::command]
fn save_settings(relay: R, relay_url: String, device_id: String, name: String) -> Result<(), String> {
    relay.save(&relay_url, &device_id, &name)?;
    relay.restart();
    Ok(())
}

#[tauri::command]
fn get_status(relay: R) -> Status {
    relay.status.lock().unwrap().clone()
}

/// Reconnects with the saved settings and reports the handshake result.
#[tauri::command]
async fn test_connection(relay: R<'_>) -> Result<String, String> {
    relay::validate_url(&relay.settings.lock().unwrap().relay_url)?;
    relay.restart();
    for _ in 0..80 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let s = relay.status.lock().unwrap().clone();
        if s.connected {
            return Ok("Terhubung".into());
        }
        if let Some(e) = s.last_error {
            return Err(e);
        }
    }
    Err("Timeout".into())
}

/// Debug helper: sends a test event to the peer.
#[tauri::command]
fn send_test(relay: R) -> Result<String, String> {
    let id = relay::event_id();
    relay.send(serde_json::json!({"type": "event", "event_id": id, "event_type": "test"}).to_string())?;
    Ok(id)
}

#[tauri::command]
fn list_inbox(relay: R) -> Vec<InboxItem> {
    relay.db.inbox_list()
}

#[tauri::command]
fn mark_inbox_read(relay: R) {
    relay.db.inbox_mark_all_read();
}

/// SIMs as reported by the Android side (`sims.json`) plus the chosen target (`sms_target.json`).
#[tauri::command]
fn list_sims(relay: R) -> Value {
    let read = |f: &str| std::fs::read(relay.dir.join(f)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let sims = read("sims.json").unwrap_or(serde_json::json!({ "permission": false, "sims": [] }));
    let target = read("sms_target.json").and_then(|t| t["sub_id"].as_i64());
    serde_json::json!({ "permission": sims["permission"], "sims": sims["sims"], "target": target })
}

/// `sub_id = None` stops forwarding. Read by the Kotlin SMS receiver on every SMS.
#[tauri::command]
fn set_target_sim(relay: R, sub_id: Option<i64>) -> Result<(), String> {
    let path = relay.dir.join("sms_target.json");
    match sub_id {
        Some(id) => std::fs::write(path, serde_json::json!({ "sub_id": id }).to_string()).map_err(|e| e.to_string()),
        None => {
            let _ = std::fs::remove_file(path);
            Ok(())
        }
    }
}

#[tauri::command]
fn clear_local_data(relay: R) {
    relay.db.clear_all();
    relay.restart();
}

/// QR text that lets a new device join the group (one-time code, 10 min).
#[tauri::command]
async fn invite(relay: R<'_>) -> Result<String, String> {
    relay.invite().await
}

/// Scanned QR text: the status-page join key, or a member's invite QR.
#[tauri::command]
fn apply_qr(relay: R, text: String) -> Result<&'static str, String> {
    relay.apply_qr(&text)
}

/// Removes a device from the group; this device's own id = leave.
#[tauri::command]
fn remove_member(relay: R, device_id: String) -> Result<(), String> {
    relay.remove_member(&device_id)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    builder
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(tauri_plugin_log::Builder::default().level(log::LevelFilter::Info).build())?;
            }
            let relay = relay::core(app.path().app_data_dir()?);
            relay.attach(app.handle().clone());
            app.manage(relay);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            get_status,
            set_share_location,
            request_locations,
            send_sos,
            get_locations,
            test_connection,
            send_test,
            list_inbox,
            mark_inbox_read,
            list_sims,
            set_target_sim,
            clear_local_data,
            invite,
            apply_qr,
            remove_member
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
