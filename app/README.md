# SIMRelay App (Tauri 2)

Rust core + Vue 3 UI (`ui/`, built by Vite into `dist/`; icons from `@tabler/icons-vue`).
`npm run dev` serves a browser preview on http://localhost:5180 with the Tauri API mocked (`ui/src/preview-mock.js`).
Android shell: `src-tauri/gen/android` (`RelayService.kt` foreground service, `SmsReceiver.kt`, `SimInfo.kt`).
Kotlin and Rust talk through files in the app data dir: `sms_spool/*.json`, `sims.json`, `sms_target.json`.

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
| `get_settings` | – | `{ relay_url, device_id, public_key }` (`public_key` = base64 SPKI for the Worker's `DEVICE_KEYS`) |
| `save_settings` | `{ relayUrl, deviceId }` | `()` or error string (`URL harus diawali wss://`, …). Reconnects immediately |
| `get_status` | – | `Status` (below) |
| `test_connection` | – | `"Terhubung"` or error: `401: kunci perangkat belum terdaftar di relay`, `Timeout`, `URL tidak valid`, `HTTP <code>` |
| `send_test` | – | event id; sends a plaintext test event to the peer (debug, until E2EE lands) |
| `list_inbox` | – | `[{ event_id, sender, body, sim_label, at, read }]`, newest first (kept 7 days) |
| `mark_inbox_read` | – | `()` |
| `list_sims` | – | `{ permission, sims: [{ sub_id, slot, label, carrier }], target }` |
| `set_target_sim` | `{ subId }` (`null` = none) | `()`. No target = nothing is forwarded |
| `clear_local_data` | – | `()`; empties inbox and outbox |

`Status`: `{ connected, last_connected, peer_online, peer_since, last_error, outbox }` (timestamps in ms; `peer_online` is `null` until known; `outbox` = SMS waiting for the peer).

| Event | Payload |
|---|---|
| `relay-status` | `Status`, on every change |
| `relay-message` | Raw relay JSON: `presence`, `event`, `ack`, `peer_offline` (events are acked by the core) |
| `inbox-new` | Inbox item, when a new SMS arrives |

`ws://` URLs are accepted only in debug builds.
