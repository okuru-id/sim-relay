#[cfg(target_os = "android")]
mod android;
mod crypto;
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
    loc_every_min: u32,
    share_status: bool,
    paused: bool,
}

#[tauri::command]
fn get_settings(relay: R) -> SettingsView {
    let s = relay.settings.lock().unwrap().clone();
    SettingsView {
        relay_url: s.relay_url,
        device_id: s.device_id,
        name: s.name,
        public_key: relay.public_key(),
        share_location: s.share_location,
        loc_every_min: s.loc_every_min,
        share_status: s.share_status,
        paused: s.paused,
    }
}

#[tauri::command]
fn set_share_location(relay: R, on: bool) -> Result<(), String> {
    relay.set_share_location(on)
}

/// Check-in interval while sharing location, 15–120 minutes.
#[tauri::command]
fn set_loc_every(relay: R, min: u32) -> Result<(), String> {
    relay.update_settings(|s| s.loc_every_min = min.clamp(15, 120))
}

/// Consent: share battery + network status with the group.
#[tauri::command]
fn set_share_status(relay: R, on: bool) -> Result<(), String> {
    relay.update_settings(|s| s.share_status = on)
}

/// "Jeda": stop sharing everything (SMS, location, status) until resumed.
#[tauri::command]
fn set_paused(relay: R, on: bool) -> Result<(), String> {
    relay.update_settings(|s| s.paused = on)
}

/// Battery/network per device (own one included): `{batt, charging, net, signal, sim, bg_ok, maker, at}`.
#[tauri::command]
fn get_statuses(relay: R) -> Value {
    Value::Object(relay.statuses.lock().unwrap().clone())
}

/// SMS this phone forwarded, with delivery status (`pending`, `delivered`, `expired`).
#[tauri::command]
fn list_sent(relay: R) -> Vec<Value> {
    relay.db.sent_list()
}

#[tauri::command]
fn get_places(relay: R) -> Vec<Value> {
    relay.places.lock().unwrap().clone()
}

#[tauri::command]
fn add_place(relay: R, name: String, lat: f64, lon: f64) -> Result<Value, String> {
    relay.add_place(&name, lat, lon)
}

#[tauri::command]
fn remove_place(relay: R, id: String) {
    relay.remove_place(&id);
}

/// Opens the phone dialer with the emergency number (never calls by itself).
#[tauri::command]
fn dial_emergency(relay: R) {
    relay.call_android_pub("dialEmergency");
}

/// Asks Android to stop battery optimisation for the app (keeps the relay alive).
#[tauri::command]
fn request_bg_exempt(relay: R) {
    relay.call_android_pub("requestBatteryExemption");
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
    relay.send_live(None, serde_json::json!({"event_id": id, "event_type": "test"}))?;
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

/// SIMs as reported by the Android side (`sims.json`) plus the chosen targets (`sms_target.json`).
#[tauri::command]
fn list_sims(relay: R) -> Value {
    let read = |f: &str| std::fs::read(relay.dir.join(f)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let sims = read("sims.json").unwrap_or(serde_json::json!({ "permission": false, "sims": [] }));
    serde_json::json!({ "permission": sims["permission"], "sims": sims["sims"], "targets": relay::target_sims(&relay.dir) })
}

/// SIMs whose SMS are forwarded (empty = none). Read by the Kotlin SMS receiver on every SMS.
#[tauri::command]
fn set_target_sims(relay: R, sub_ids: Vec<i64>) -> Result<(), String> {
    let path = relay.dir.join("sms_target.json");
    if sub_ids.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    std::fs::write(path, serde_json::json!({ "sub_ids": sub_ids }).to_string()).map_err(|e| e.to_string())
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

/// Linux autostart entry (XDG): starts hidden in the tray at login.
#[cfg(target_os = "linux")]
fn autostart_file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").map(Into::into).or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    Some(base.join("autostart/simrelay.desktop"))
}

#[cfg(target_os = "linux")]
fn write_autostart(on: bool) -> Result<(), String> {
    let f = autostart_file().ok_or("Folder konfigurasi tidak ditemukan")?;
    if !on {
        let _ = std::fs::remove_file(f);
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=SIMRelay\nComment=Relay SMS & keamanan keluarga\nExec=\"{}\" --hidden\nIcon=simrelay\nX-GNOME-Autostart-enabled=true\nTerminal=false\n",
        exe.display()
    );
    std::fs::write(f, entry).map_err(|e| e.to_string())
}

/// Desktop: run at login (hidden in the tray). Mobile: always false.
#[tauri::command]
fn get_autostart() -> bool {
    #[cfg(target_os = "linux")]
    return autostart_file().is_some_and(|f| f.exists());
    #[cfg(not(target_os = "linux"))]
    false
}

#[tauri::command]
fn set_autostart(on: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return write_autostart(on);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = on;
        Err("Hanya untuk desktop".into())
    }
}

#[cfg(desktop)]
fn show(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Tray icon (desktop): click or "Buka" shows the window, "Keluar" really quits.
#[cfg(desktop)]
fn tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let open = MenuItem::with_id(app, "open", "Buka SIMRelay", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Keluar", true, None::<&str>)?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .tooltip("SIMRelay")
        .menu(&Menu::with_items(app, &[&open, &quit])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|t, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show(t.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // Must be the first plugin: a second launch shows the running instance (which may be hidden in
    // the tray) and exits before it opens a window or the relay. Autostart's --hidden stays hidden.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
        if !args.iter().any(|a| a == "--hidden") {
            show(app);
        }
    }));
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    builder
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(tauri_plugin_log::Builder::default().level(log::LevelFilter::Info).build())?;
            }
            let relay = relay::core(app.path().app_data_dir()?);
            // Desktop (runs in the tray): the same notifications Android shows, via the desktop's
            // notification service. Label only for SMS (PRD §6); other core calls are Android-only.
            #[cfg(target_os = "linux")]
            let _ = relay.notifier.set(Box::new(|method: &str, arg: Option<&str>| {
                let (body, urgent) = match method {
                    "notifySms" => ("SMS baru dari SIM target".to_string(), false),
                    "notifySos" => (format!("SOS dari {}. Buka SIMRelay untuk melihat lokasi.", arg.unwrap_or("keluarga")), true),
                    "notifyAlert" => (arg.unwrap_or("Peringatan baru").to_string(), false),
                    _ => return,
                };
                let mut n = notify_rust::Notification::new();
                n.summary("SIMRelay").body(&body).icon("simrelay").appname("SIMRelay");
                if urgent {
                    n.urgency(notify_rust::Urgency::Critical);
                }
                let _ = n.show();
            }));
            relay.attach(app.handle().clone());
            app.manage(relay);
            // Desktop "Pindai QR" uses the PC camera via getUserMedia; WebKitGTK denies it unless allowed here.
            #[cfg(target_os = "linux")]
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.with_webview(|wv| {
                    use webkit2gtk::{PermissionRequestExt, SettingsExt, UserMediaPermissionRequest, WebViewExt};
                    use webkit2gtk::glib::object::Cast;
                    let v = wv.inner();
                    if let Some(s) = WebViewExt::settings(&v) { s.set_enable_media_stream(true); }
                    // Fixed phone-sized frame: no page zoom (touchpad pinch, or any zoom-level change).
                    use gtk::prelude::WidgetExt;
                    v.connect_event(|_, e| {
                        if e.event_type() == gtk::gdk::EventType::TouchpadPinch { gtk::glib::Propagation::Stop } else { gtk::glib::Propagation::Proceed }
                    });
                    v.connect_zoom_level_notify(|v| if v.zoom_level() != 1.0 { v.set_zoom_level(1.0) });
                    v.connect_permission_request(|_, req| {
                        if req.downcast_ref::<UserMediaPermissionRequest>().is_none() { return false; }
                        req.allow();
                        true
                    });
                });
            }
            #[cfg(desktop)]
            tray(app)?;
            // Desktop: autostart on by default (once; the user can turn it off in Profil).
            // Started at login with --hidden: stay in the tray, no window.
            #[cfg(target_os = "linux")]
            {
                let flag = app.path().app_data_dir()?.join("autostart_init");
                if !flag.exists() && write_autostart(true).is_ok() {
                    let _ = std::fs::write(flag, "1");
                }
                if std::env::args().any(|a| a == "--hidden") {
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.hide();
                    }
                }
            }
            Ok(())
        })
        // Desktop: closing the window only hides it; the relay keeps running in the tray.
        .on_window_event(|w, e| {
            #[cfg(desktop)]
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = w.hide();
            }
            #[cfg(mobile)]
            let _ = (w, e);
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
            set_target_sims,
            clear_local_data,
            invite,
            apply_qr,
            remove_member,
            set_loc_every,
            set_share_status,
            set_paused,
            get_statuses,
            list_sent,
            get_places,
            add_place,
            remove_place,
            dial_emergency,
            request_bg_exempt,
            get_autostart,
            set_autostart
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
