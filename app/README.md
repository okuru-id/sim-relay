# SIMRelay App (Tauri 2)

Rust core + Vue 3 UI (`ui/`, built by Vite into `dist/`; icons from `@tabler/icons-vue`).
`npm run dev` serves a browser preview on http://localhost:5180 with the Tauri API mocked (`ui/src/preview-mock.js`).
Android shell: `src-tauri/gen/android` (`RelayService.kt` foreground service, `SmsReceiver.kt`, `SimInfo.kt`).
Kotlin and Rust talk through files in the app data dir: `sms_spool/*.json`, `sims.json`, `sms_target.json`.
The Rust relay core runs once per process and does not need the UI: `RelayService` starts it through JNI (`Core.kt` → `src/android.rs`),
including after reboot/app update (`BootReceiver.kt`) and when Android restarts the sticky service. New-SMS notifications are posted by `Core.notifySms()`.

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
| `get_settings` | – | `{ relay_url, device_id, name, public_key }` |
| `save_settings` | `{ relayUrl, deviceId, name }` | `()` or error string (`URL harus diawali wss://`, …). Reconnects immediately |
| `get_status` | – | `Status` (below) |
| `test_connection` | – | `"Terhubung"` or error: `401: kunci perangkat belum terdaftar di relay`, `Timeout`, `URL tidak valid`, `HTTP <code>` |
| `send_test` | – | event id; sends a plaintext test event to the peer (debug, until E2EE lands) |
| `list_inbox` | – | `[{ event_id, sender, body, sim_label, at, read }]`, newest first (kept 7 days) |
| `mark_inbox_read` | – | `()` |
| `list_sims` | – | `{ permission, sims: [{ sub_id, slot, label, carrier }], target }` |
| `set_target_sim` | `{ subId }` (`null` = none) | `()`. No target = nothing is forwarded |
| `clear_local_data` | – | `()`; empties inbox and outbox |
| `invite` | – | QR text `{"t":"simrelay-join","v":2,"u":<relay url>,"k":<one-time code>}` for a new device (10 min) |
| `apply_qr` | `{ text }` | `"joining"`: status-page key (needs URL set) or a member's invite QR; joins and stores the token |
| `remove_member` | `{ deviceId }` | `()`; removes that device from the group, own id = leave |
| `set_share_location` | `{ on }` | `()`; Berbagi Lokasi on (asks Android for location access, sends a fix every 5 min and on request) or off (tells the group) |
| `request_locations` | – | `()`; asks every sharing member for a fresh fix |
| `send_sos` | – | number of devices it was queued for; emergency event (with own position if Berbagi Lokasi is on), queued like SMS. Receivers store it in the inbox (`sim_label: "SOS"`), put the position on the map and show an urgent notification |
| `get_locations` | – | `{ [device_id]: {lat, lon, acc, at} \| {off, at} }`, own phone included; updates arrive as the `location` event `{device_id, loc}` |

`Status`: `{ connected, last_connected, last_error, outbox, joined, members }` (`members` = other devices `{ device_id, name, public_key, online, seen_at }`; `outbox` = SMS copies waiting for their recipient).

| Event | Payload |
|---|---|
| `relay-status` | `Status`, on every change |
| `relay-message` | Raw relay JSON: `welcome`, `members`, `invite`, `event`, `ack`, `peer_offline` (events are acked by the core) |
| `inbox-new` | Inbox item, when a new SMS arrives |

`ws://` URLs are accepted only in debug builds. Relay protocol: see `../worker/README.md`.
