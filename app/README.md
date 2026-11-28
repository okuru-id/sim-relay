# SIMRelay App (Tauri 2)

Rust core + Vue 3 UI (`ui/`, built by Vite into `dist/`; icons from `@tabler/icons-vue`).
`npm run dev` serves a browser preview on http://localhost:5180 with the Tauri API mocked (`ui/src/preview-mock.js`).
Android shell: `src-tauri/gen/android` (`RelayService.kt` foreground service, `SmsReceiver.kt`, `SimInfo.kt`).
Kotlin and Rust talk through files in the app data dir: `sms_spool/*.json`, `sims.json`, `sms_target.json`,
`loc.json` (a fix), `dev.json` (battery/network, written every minute by `Core.writeStatus()`).
The Rust relay core runs once per process and does not need the UI: `RelayService` starts it through JNI (`Core.kt` → `src/android.rs`),
including after reboot/app update (`BootReceiver.kt`) and when Android restarts the sticky service. New-SMS notifications are posted by `Core.notifySms()`, SOS by `notifySos()`, other alerts by `notifyAlert()`.
Android Auto Backup (`res/xml/backup_rules.xml`, `data_extraction_rules.xml`) keeps settings/token, `device.key`, pins,
SIM targets, places and the database, so a reinstall rejoins the same group (Google backup must be on). Test: `adb shell bmgr backupnow app.simrelay`.
Desktop (Linux) keeps the same files in `~/.local/share/app.simrelay/`; the `.deb` has no maintainer scripts, so
`apt remove`/`purge` and reinstalling leave it untouched. Moving to another PC = copy that folder (while the app is closed).
`Watchdog.kt` (inexact 15-minute alarm) restarts the service if the OS/OEM killed it.

**E2EE** (`src/crypto.rs`): every event goes to the relay as `{type:"event", event_id, to, c}`, where `c` =
AES-256-GCM over the event JSON, key = HKDF-SHA256(ECDH(P-256 own key, recipient key)), AAD = `event_id|from|to`.
Members' keys are pinned on first sight (`pins.json`); a later different key is flagged (`key_changed`) and nothing
is exchanged with that device until it is removed and invited again. Unencrypted or undecryptable events are dropped.
`cargo test -- --ignored e2e` runs two devices against a local `wrangler dev` (see the test for the env vars).

```bash
npm install
export ANDROID_HOME=~/Android/Sdk NDK_HOME=$ANDROID_HOME/ndk/<version>
cargo tauri android build --debug --apk --target aarch64   # arm64 phone
cargo tauri android dev                                    # emulator/device
```

## Backend API for the UI

`withGlobalTauri` is on: use `window.__TAURI__.core.invoke` and `window.__TAURI__.event.listen`.

| Command | Args | Returns |
|---|---|---|
| `get_settings` | – | `{ relay_url, device_id, name, public_key, share_location, loc_every_min, share_status, paused }` |
| `save_settings` | `{ relayUrl, deviceId, name }` | `()` or error string (`URL harus diawali wss://`, …). Reconnects immediately |
| `get_status` | – | `Status` (below) |
| `test_connection` | – | `"Terhubung"` or error: `401: kunci perangkat belum terdaftar di relay`, `Timeout`, `URL tidak valid`, `HTTP <code>` |
| `send_test` | – | event id; sends an (encrypted) test event to the online members |
| `list_inbox` | – | `[{ event_id, sender, body, sim_label, at, read }]`, newest first (kept 7 days). Besides SMS, `sim_label` `SOS`, `Baterai`, `Sistem` (member offline/back), `Tempat` (arrived/left a place) |
| `list_sent` | – | SMS this phone forwarded: `[{ event_id, sender, body, at, status }]`, `status` = `pending`/`delivered`/`expired` |
| `mark_inbox_read` | – | `()` |
| `list_sims` | – | `{ permission, sims: [{ sub_id, slot, label, carrier }], targets: [sub_id] }` |
| `set_target_sims` | `{ subIds }` (`[]` = none) | `()`; SMS of every listed SIM is forwarded (`sms_target.json` `{"sub_ids":[…]}`) |
| `clear_local_data` | – | `()`; empties inbox and outbox |
| `invite` | – | QR text `{"t":"simrelay-join","v":2,"u":<relay url>,"k":<one-time code>}` for a new device (10 min) |
| `apply_qr` | `{ text }` | `"joining"`: status-page key (needs URL set) or a member's invite QR; joins and stores the token |
| `remove_member` | `{ deviceId }` | `()`; removes that device from the group, own id = leave |
| `set_share_location` | `{ on }` | `()`; Berbagi Lokasi on (asks Android for location access, sends a fix every `loc_every_min` and on request) or off (tells the group) |
| `set_loc_every` | `{ min }` | `()`; check-in interval, clamped to 15–120 minutes |
| `set_share_status` | `{ on }` | `()`; share battery/network (and battery alerts at 20%/10%) with the group |
| `set_paused` | `{ on }` | `()`; "Jeda": no SMS, location or status leaves the phone (SOS still does) |
| `get_statuses` | – | `{ [device_id]: { batt, charging, net, signal, sim, bg_ok, maker, at } }`, own phone included; updates arrive as `dev-status` `{device_id, status}` |
| `get_places` / `add_place` / `remove_place` | – / `{ name, lat, lon }` / `{ id }` | places (radius 250 m) for arrived/left alerts, computed on this phone from members' fixes, 10 min cooldown |
| `dial_emergency` | – | opens the dialer with 112 (never calls by itself) |
| `request_bg_exempt` | – | asks Android to exempt the app from battery optimisation |
| `request_locations` | – | `()`; fresh fix for this phone (shown locally, sent only if sharing) + asks every sharing member for theirs |
| `send_sos` | – | number of devices it was queued for; emergency event (with own position if Berbagi Lokasi is on), queued like SMS. Receivers store it in the inbox (`sim_label: "SOS"`), put the position on the map and show an urgent notification |
| `get_locations` | – | `{ [device_id]: {lat, lon, acc, at} \| {off, at} }`, own phone included; updates arrive as the `location` event `{device_id, loc}` |

`Status`: `{ connected, last_connected, last_error, outbox, joined, members, is_main, fingerprint }` (`members` = other devices `{ device_id, name, public_key, online, seen_at, main, fingerprint, key_changed }`; `outbox` = event copies waiting for their recipient).
A member offline for more than 45 minutes gives one local `Sistem` alert, and one when it is back.

| Event | Payload |
|---|---|
| `relay-status` | `Status`, on every change |
| `relay-message` | Raw relay JSON: `welcome`, `members`, `invite`, `event`, `ack`, `peer_offline` (events are acked by the core) |
| `inbox-new` | Inbox item, when a new SMS or alert arrives |
| `location` / `dev-status` | `{device_id, loc}` / `{device_id, status}` |

`ws://` URLs are accepted only in debug builds. Relay protocol: see `../worker/README.md`.
