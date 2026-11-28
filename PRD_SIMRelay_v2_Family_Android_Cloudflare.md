# PRD — SIMRelay Family v2

**Status:** Digantikan oleh `PRD_SIMRelay_v3_Live_Relay.md` (arsip, tidak dipakai lagi)  
**Tanggal:** 28 November 2026  
**Produk:** Dua aplikasi Android (build APK yang sama) + Cloudflare Workers + Workers KV  
**Distribusi:** Private signed APK (penggunaan keluarga), bukan publikasi Google Play pada MVP  
**Constraint:** Tanpa FCM, tanpa VPS, tanpa database SQL terkelola, tanpa aplikasi Telegram untuk pengguna

## 1. Executive Summary

SIMRelay adalah aplikasi Android untuk dua anggota keluarga yang saling berbagi informasi tertentu secara sadar: SMS yang diterima pada SIM target, check-in GPS, SOS, baterai, konektivitas, dan event geofencing. Seluruh data yang diizinkan tampil **langsung di dalam APK** di kedua perangkat. Cloudflare Workers adalah relay HTTPS; Workers KV menyimpan antrean ciphertext dan status minimum dengan TTL. Telegram tidak menjadi UI ataupun jalur sinkronisasi utama; integrasi bot opsional untuk arsip non-sensitif saja.

### Alasan bisnis

Suami memiliki dua nomor (satu eSIM) dengan paket internet yang sudah aktif; istri juga memiliki dua nomor. Agar tidak membeli paket tambahan, satu SIM fisik milik suami dipasang pada HP istri. Namun nomor tersebut masih diperlukan suami untuk SMS/OTP. SIMRelay meneruskan SMS *khusus SIM yang dipilih* dari HP istri ke APK suami, tanpa mengirim SMS dari SIM pribadi istri.

### Prinsip produk

1. **Visible in APK:** dashboard, SMS, status baterai, GPS, SOS, dan aktivitas ditampilkan di aplikasi, bukan Telegram.
2. **Explicit consent:** kedua perangkat memasang aplikasi secara sadar; istri dapat menonaktifkan SMS sharing dan location sharing secara terpisah.
3. **No SQL database:** backend tidak memerlukan PostgreSQL, D1, SQLite, atau server VPS. **KV tetap merupakan storage server-side**, diperlukan agar data dapat diambil saat HP penerima sebelumnya offline.
4. **No FCM:** sync on foreground, refresh manual, dan periodic best-effort background. Push instan ketika app tidak aktif **tidak dijamin**.
5. **Privacy by design:** minimisasi data, enkripsi end-to-end pada event sensitif sebagai target implementasi, TTL pendek, auth kuat, notifikasi lokal tanpa isi sensitif pada lock screen.

## 2. Personas dan Deployment

| Peran | Perangkat | Kebutuhan |
|---|---|---|
| Suami | HP 1, SIM miliknya yang lain/eSIM | Melihat SMS SIM target yang ada di HP istri, lokasi dan status yang dibagikan, SOS |
| Istri | HP 2, SIM istri + SIM fisik suami | Memakai paket internet SIM target, memonitor izin, mengirim check-in dan SOS, melihat status pasangan yang dibagikan |

Satu APK mendukung kedua peran. Peran tidak memberikan akses otomatis: masing-masing kapabilitas memiliki consent scope dan tujuan yang terlihat.

## 3. Scope dan Prioritas

| ID | Fitur | Prioritas MVP | Catatan |
|---|---|---|---|
| F01 | QR/invite pairing dua perangkat | P0 | Key verification kedua pihak |
| F02 | Seleksi dan verifikasi SIM target | P0 | Fail-closed jika SIM ambigu |
| F03 | SMS baru per SIM + sync ke APK pasangan | P0 | Hanya yang disetujui; OTP mask default |
| F04 | Inbox/activity history lokal | P0 | Cache ciphertext didekripsi lokal |
| F05 | Cloudflare Worker API + KV event queue | P0 | TTL dan ack per perangkat |
| F06 | Foreground sync & manual refresh | P0 | No FCM |
| F07 | Notifikasi lokal dan Notification Center | P0 | Android 13+ POST_NOTIFICATIONS |
| F08 | Privacy Center / revoke / delete | P0 | Controls on device |
| F09 | GPS check-in periodik/manual | P1 | Off by default; 15–120 min best effort |
| F10 | SOS Emergency | P1 | Manual action, explicit send, high priority |
| F11 | Low Battery Alert | P1 | Threshold 20%/10% anti-spam |
| F12 | SIM & Network Health | P1 | Last-known + stale indicator |
| F13 | Safe Arrival / Geofencing | P2 | Opt-in per place, entry/exit/dwell |
| F14 | Missing Check-in Alert | P2 | Worker Cron + KV last-seen |
| F15 | Telegram Bot archive | Optional | Bukan sumber data utama, tidak default untuk OTP/GPS |

**Out of scope MVP:** voice/video calls, remote device control, silent monitoring, root, reading old SMS, SMS reply from partner device, tracking realtime nonstop, guarantee of instant background push, Google Play release.

## 4. Architecture — Final Decision

```mermaid
flowchart TD
  H1["Android APK: HP suami"] <-->|HTTPS sync| API["Cloudflare Workers + Hono"]
  H2["Android APK: HP istri"] <-->|HTTPS sync| API
  API <--> KV["Workers KV: encrypted events + TTL"]
  CRON["Cloudflare Cron"] --> API
  API -. optional .-> BOT["Telegram bot/archive"]
```

### Komponen

| Komponen | Teknologi | Tanggung jawab |
|---|---|---|
| Android UI | Kotlin, Jetpack Compose, Material 3 | Home, SMS, Location, Safety, Events, Settings |
| Device local DB | Room (SQLite lokal, bukan backend DB) | Cache SMS/event, cursor, queue offline, consent |
| Secret protection | Android Keystore | Wrap key dan token perangkat |
| Background | BroadcastReceiver + WorkManager | Incoming SMS, outgoing retry, periodic sync |
| Local notifications | NotificationManager/NotificationCompat | Notification channels dan permission |
| Geo | Fused Location Provider + GeofencingClient | Check-in dan safe-place event |
| API | Cloudflare Workers TypeScript + Hono | Auth, routing, upload, fetch, ack, delete |
| Temporary storage | Workers KV | Key-per-event, cursor index, last heartbeat, TTL |
| Scheduler | Cron Trigger | Detect overdue check-ins, expiry housekeeping |

### Why not Telegram-as-database?

Telegram Bot API bisa mengirim pesan ke chat/channel, tetapi tidak menyediakan query histori bebas yang diperlukan APK untuk fetch, pagination, ack, dan resume sync. `getUpdates` tidak setara dengan message history store. Telegram disimpan sebagai **opsi arsip**, bukan sebagai message broker utama.

### Workers KV constraints

Workers KV **eventually consistent** antar lokasi dan bukan queue transaksional. Sistem harus toleran terhadap delay, duplikasi, retry, dan replay; tidak boleh bergantung pada read-after-write instan. Semua pesan diberi UUID dan TTL, lalu dide-duplikasi di Android. Jangan menaruh seluruh inbox dalam satu KV key (lost update pada concurrent writes). Per-key event immutable dan indeks sharded per perangkat/per periode; uji list pagination, akuntansi write, dan batas quota gratis. Untuk kebutuhan realtime/strict ordering di kemudian hari, pertimbangkan Durable Objects, tetapi itu menambah storage state backend.

## 5. Data Flow dan Sinkronisasi

### SMS dari HP istri ke HP suami

```mermaid
sequenceDiagram
  participant I as HP Istri
  participant W as Worker
  participant K as KV
  participant S as HP Suami
  I->>I: SMS received, verify SIM + consent
  I->>I: Mask OTP / encrypt event locally
  I->>W: POST event with auth + idempotency key
  W->>K: Store immutable ciphertext with TTL
  W-->>I: Accepted + event ID
  S->>W: GET events after cursor
  W->>K: List and get pending events
  W-->>S: Encrypted events + cursor
  S->>S: Verify + decrypt + save local
  S->>W: ACK ids (best effort)
```

- Android `SMS_RECEIVED_ACTION`, `RECEIVE_SMS`. Reconstruction multi-part SMS; `subscriptionId` mungkin tidak ada; **drop/fail closed** bila tidak bisa memastikan SIM target.
- Proses receiver singkat, enqueue ke WorkManager. Jangan menyimpan/menulis SMS ke logcat. Tidak membaca inbox SMS lama.
- SMS selalu diambil dari perangkat yang memegang SIM. Tidak ada bypass OTP atau perubahan operator.
- Reconcile setelah kehilangan koneksi: sender local encrypted queue -> Worker; receiver downloads unacked; local dedupe UUID. Delivery bisa **at least once**, bukan exactly once.

### Background behavior tanpa FCM

| State APK penerima | Sinkronisasi | Ekspektasi |
|---|---|---|
| App terbuka | Foreground polling adaptif 15–30 detik, refresh manual | Nyaris realtime jika jaringan stabil |
| App background | WorkManager periodic >=15 menit, Android dapat menunda | Tidak instan; latency tidak dijamin |
| App force-stopped oleh pengguna | Tidak berjalan sampai dibuka ulang | Event tetap di KV sampai TTL |
| Device offline/baterai habis | Tidak bisa fetch | Menunggu reconnect sebelum TTL |

Polling foreground berhenti saat tidak terlihat; jangan membuat background service permanen atau mengakali battery restrictions. Tampilkan `Last synced` dan `Last event received`, bukan label real-time palsu.

### API endpoints (v1)

| Method | Path | Scope | Behavior |
|---|---|---|---|
| POST | `/v1/pair/init` | authenticated device | Create short-lived signed invite, no plaintext shared secret in QR |
| POST | `/v1/pair/accept` | invite + second device approval | Confirm peer public key fingerprint |
| POST | `/v1/events` | `event:write` | Event ciphertext with `event_id`, destination, TTL |
| GET | `/v1/events?cursor=...` | `event:read` | Fetch bounded batch sorted by stable cursor (best effort) |
| POST | `/v1/events/ack` | `event:ack` | Receiver acknowledgement, idempotent |
| GET | `/v1/device/status` | paired device | Last-known state; show measured_at |
| POST | `/v1/heartbeat` | `heartbeat:write` | Update last-seen, non-sensitive status only |
| POST | `/v1/pair/revoke` | device owner | Revoke sender/receiver abilities, rotate credentials |
| DELETE | `/v1/events` | authorized device | Delete owned event keys; deletion may propagate asynchronously |

**Pairing implementation note:** a fully dynamic, durable pairing registry contradicts a strictly stateless backend. For MVP with exactly two phones, prefer one-time enrollment using a pre-provisioned family secret plus per-device asymmetric keypair and manual confirmation. Store minimal revocation/version state in KV; if requirement changes to literally zero external storage, pairing must be configured out of band and offline delivery will not be supported.

## 6. Security and Privacy Architecture

- **No covert monitoring:** app icon visible, status active, disclosure screen on both phones, explicit consent on the sending phone. No remote re-enabling of permissions.
- **Separate consent scopes:** `sms_target`, `location_checkin`, `geofencing`, `battery_health`, `sos`, `device_status`. Toggle changes are applied on source device.
- **E2EE target:** during pairing, devices exchange verified public keys; sender encrypts payload to receiver using modern audited crypto (e.g. X25519 key agreement + HKDF + AES-256-GCM with nonce uniqueness and authenticated metadata). Server handles ciphertext only. Use established crypto libraries; do not invent cryptographic primitives. Key rotation and lost-device re-pairing required.
- **Device auth:** request signing (timestamp + nonce + body hash + path), TLS, short replay window; KV replay marker TTL if strict replay rejection is required; per-device scopes, server-side allowlist, rate limits.
- **Data minimization:** KV stores ciphertext, event type, event ID, destination pseudonym, created/expiry timestamps, and required sync metadata only. No phone numbers/OTP/coordinates in plaintext KV keys, logs or traces.
- **OTP:** masked by default before encryption/sync; full OTP forwarding requires deliberate high-risk opt-in and biometric confirmation; disable rich preview and screenshot for sensitive screens if appropriate. OTP transfer increases account takeover risk.
- **Retention:** SMS event in KV max 24h; SOS max 24h with late delivery clearly labeled; GPS check-in 2h; status heartbeat 48h; geofence events 2h. Local history configurable, default 7 days with manual delete. Retention subject to testing and user preferences.
- **Revoke:** source immediately stops emitting; backend denies revoked device on subsequent calls; rotate keys. Messages already decrypted on recipient cannot be cryptographically recalled.
- **Telegram:** off by default; if enabled, only non-sensitive event summaries, never plain OTP or precise GPS unless separately explicitly approved. Telegram bot chats aren't E2EE Secret Chats.
- **Notifications:** lock screen hides SMS bodies, OTP and location; event label only. Unauthorized access should not expose secrets.
- **Safety:** SOS is best effort; if no network, show queued/not delivered; do not present as replacement for emergency calls.

## 7. User Experience and Screen Specification

Navigation: **Home / SMS / Location / Activity / Settings**, with prominent SOS action in Home and Safety screen.

### Home

- Device switcher `HP Saya` / `HP Pasangan`, with nickname and consent indicators.
- Cards: Battery %, SIM/network, last heartbeat, last GPS timestamp, forwarding status, unread events.
- Stale badges for `Last seen > threshold`, clear offline versus stale distinction.
- SOS card is prominent and labeled whose SOS is being sent.

### SMS

- Inbox of only authorized SIM-target messages, grouped by day; sender, preview masked, date/time, source SIM label.
- Delivery badges `Pending`, `Synced`, `Failed`, `Expired`; manual refresh and local search; no remote SMS reply in MVP.
- Sensitive content hidden on initial view; optional reveal with biometric after explicit policy configuration.

### Location

- Latest authorized check-in: map pin, age, accuracy, source device, timestamp. Check-in history limited and local; no continuous route map by default.
- Sender controls: `Share location` opt-in, schedule 15/30/60/120 min, `Check in now`, `Stop sharing`.
- Receiver may send **check-in request** only as queued consent request; source app displays request for user approval when it next syncs. No remote location grab.

### Safety / SOS

- Big manual SOS button, 5-second countdown + Cancel; send message and optional current location (with local permission).
- Clear queue status and delayed-delivery warning; `Call emergency services` opens dialer, never automatic.
- Battery threshold and geofence rules are separately configurable.

### Activity & Notifications

- Categories: SMS, Location, SOS, Battery, SIM & Network, Geofence, Sync/System.
- Notification Center local with time, status, read/unread, event detail; never stores raw sensitive payload in notification tray.
- Android 13+ notification permission `POST_NOTIFICATIONS`; user can disable channels.

### Pairing & Privacy

- QR verification screen with recipient fingerprints, device nicknames and consent toggles.
- `Pause`, `Remove paired device`, `Delete local data`, `Revoke remote access`, session health/last sync.
- Source device can revoke location and SMS independently without asking remote partner.

## 8. Functional Requirements (Acceptance-oriented)

| ID | Requirement | Acceptance |
|---|---|---|
| FR-01 | Pairing 2 devices | Both approve; QR verified; wrong code refused |
| FR-02 | SIM selection | Only target subscription forwarded; ambiguity = no forward |
| FR-03 | SMS receiver | New SMS and multipart reconstructed; other SIM ignored |
| FR-04 | Encryption | Ciphertext stored; backend cannot read plaintext fields |
| FR-05 | Offline outbox | Retries after internet returns; queue persistence across restart |
| FR-06 | Fetch & cursor | Receiver retrieves pending items within TTL without silent loss on normal retries |
| FR-07 | Dedupe | Event UUID creates single local record despite repeated fetch |
| FR-08 | OTP privacy | Masked by default everywhere, including lock screen |
| FR-09 | Manual/foreground sync | Refresh works, last-sync clearly displayed |
| FR-10 | Background sync | Best-effort periodic; no promise of instant updates |
| FR-11 | Local notifications | New events notify locally only when OS permission granted |
| FR-12 | Location consent | Off by default, source can revoke without peer permission |
| FR-13 | GPS check-in | Time, accuracy and location freshness visible in APK |
| FR-14 | SOS | Explicit action; offline/timeout state visible; retry labeled delayed |
| FR-15 | Battery threshold | At most 1 event per threshold per discharge cycle |
| FR-16 | SIM/network health | Last measured time and unknown state shown, never fabricated |
| FR-17 | Geofencing | Entry/exit/dwell only for user-defined areas; cooldown |
| FR-18 | Missing check-in | Cron checks last heartbeat and sends **event to KV** for APK to read later; no instant alert when recipient app inactive |
| FR-19 | Revoke | No new authorized remote reads/writes following revocation propagation |
| FR-20 | Delete & expiry | Sensitive pending event expires according TTL, local delete works |

## 9. Feature-specific Rules

### 9.1 GPS

Android Fused Location Provider; coarse/fine permissions based on feature, `ACCESS_BACKGROUND_LOCATION` required for background location on Android 10+ and must be requested with a clear explanation. Use fresh fix within timeout, never label old fix as fresh. Periodic WorkManager minimum 15 minutes; delivery is not clock-accurate. Default interval 60 min.

### 9.2 SOS

Manual trigger, priority queue, 5-second cancel, location optional, battery + timestamp included only as allowed. Display `Sent`, `Pending`, `Failed`, `Delayed`. SOS can be sent without location. Do not suppress SOS under app quiet hours.

### 9.3 Low Battery

Threshold default 20%/10%; use battery broadcasts and level when available without constant polling. Anti-spam and reset after meaningful recharge (e.g. above 30%).

### 9.4 SIM & Network Health

SubscriptionManager and Telephony callbacks as permitted by Android; ConnectivityManager network validation. Report `SIM_CHANGED`, `SIM_UNKNOWN`, `NO_SERVICE`, `INTERNET_UNAVAILABLE`, `RELAY_AUTH_FAILED`, `UP_TO_DATE`. Device cannot send error externally while offline; peer sees last known timestamp.

### 9.5 Safe Arrival / Geofencing

Google GeofencingClient, entry/exit/dwell; radius initial 250m, cooldown 5–10 min, background permission, correct handling if Wi-Fi/GPS unavailable. No continuous tracking or recording of whole paths.

### 9.6 Missing Check-in Alert

Each device writes heartbeat (`device_id`, last_seen, consent version, optional non-sensitive battery) to KV every target 15 min best effort. Worker Cron every 5–15 min reads last-seen and checks overdue threshold (e.g. 45 min = 15 min interval + 30 min grace), emits one `MISSING_CHECKIN` encrypted/sanitized event and one recovery event on reconnection, with dedupe key. **Without FCM**, recipient sees alert when next foreground/background sync occurs, not when the other device initially goes missing. A no-database-SQL requirement is satisfied; zero storage would make this impossible.

## 10. KV Data Contract

Suggested key structure (no PII in key):

```text
family/{familyId}/device/{deviceId}/event/{eventId}
family/{familyId}/device/{deviceId}/page/{shardId}
family/{familyId}/heartbeat/{deviceId}
family/{familyId}/revocation/{deviceId}
family/{familyId}/alert/{alertType}/{deviceId}
```

Encrypted event example (illustrative; ciphertext placeholder):

```json
{
  "event_id": "uuid-v7",
  "type": "sms.received",
  "source_device": "pseudonymous-id",
  "destination_device": "pseudonymous-id",
  "created_at": "2026-11-28T15:00:00Z",
  "expires_at": "2026-11-29T15:00:00Z",
  "consent_scope": "sms_target",
  "crypto_version": 1,
  "ciphertext": "BASE64_ENCRYPTED_PAYLOAD"
}
```

**Engineering spike required:** KV supports event-per-key and `list(prefix)` but eventual consistency, paginated listing and lack of atomic multi-key transactions can cause delayed event discoverability. Validate under concurrent writes; if missed events cannot be tolerated, migrate queue to Durable Object or managed message queue. Do not claim exactly-once semantics.

## 11. Non-Functional Requirements

| Area | Target |
|---|---|
| Availability | Works for basic upload/fetch when connectivity and Cloudflare available; no SLA on free tier |
| Foreground sync | Target displayed event within 30–60s under normal conditions; excludes KV propagation delays |
| Background | >=15m best-effort scheduling; actual delay can be much longer |
| Battery | Event-driven, no always-on tracking or foreground polling when app background |
| Security | Signed device requests, TLS, E2EE payload, replay guard, short TTL, rate limiting |
| Privacy | No analytics/ad SDK, no plaintext sensitive server logs, consent-per-feature |
| Accessibility | Bahasa Indonesia first; large SOS, clear status, dark/light mode |
| Failure handling | Retry with jitter, explicit stale/pending/failed states, expiration |
| Portability | Backend independently deployable using Wrangler; no provider-specific SDK in Android except HTTPS |

## 12. Acceptance Test Matrix

| Test | Expected |
|---|---|
| SMS to target SIM | Appears once in authorized paired APK after sync |
| SMS to wife's personal SIM | Never appears in paired APK |
| SIM changed / no subscription metadata | Forward stops pending revalidation |
| OTP in default mode | Masked locally, over wire, KV, and notification preview |
| Wi-Fi/data disconnected | Event encrypted in local outbox; upload resumes on reconnection |
| Receiver offline 4 hours | Events still accessible within 24h TTL and local deduped |
| Recipient opens APK | Immediate manual/foreground sync and clear timestamp |
| Recipient background | No promise instant push; periodic worker eventually attempts sync |
| Source location permission revoked | Future check-ins stop, UI warns, peer data becomes stale |
| SOS without GPS | SOS event still transmitted or visibly queued |
| GPS fix stale | UI marks stale; no false live coordinate |
| Battery 20%, 10% | Exactly one alert per threshold per discharge cycle |
| Telephony offline | Network status locally updated; remote shows stale until sync |
| Geofence false reentry | Cooldown/dwell prevents alert storms |
| Overdue heartbeat | Cron emits missing-check-in event once, receiver fetches on next sync |
| Device reconnect | Recovery event, alert state reset |
| Wrong/expired device token | 401/403; no event disclosure |
| Forged/replayed request | Auth rejects according replay policy |
| Pair revoked | Future events inaccessible after revocation becomes effective |
| KV delayed propagation | Event eventually visible; no duplicate local item |
| KV quota exceeded | Clear error; local queue retained; no silent data loss |
| Telegram unavailable | Core app sync unaffected |
| Lock screen notification | No OTP, precise GPS, or secret shown |
| Both devices reinstall | New pairing/keys; previous ciphertext may become unreadable by design |

## 13. Delivery Plan

| Fase | Durasi perkiraan | Deliverable |
|---|---|---|
| Discovery & hardware validation | 2–3 hari | Test target phone dual-SIM, SMS_RECEIVED, OEM background restrictions |
| Worker/KV/E2EE proof-of-concept | 3–5 hari | Auth, encrypted event, TTL, fetch/ack, concurrency test |
| Android MVP | 5–8 hari | Pairing, SMS, inbox, manual/foreground sync, local notifications |
| Resilience and security | 3–5 hari | Offline, rotation, revoke, privacy/consent QA |
| Safety P1 | 4–7 hari | GPS check-in, SOS, battery, network health |
| Family P2 | 3–5 hari | Geofencing, cron missing-checkin, status recovery |
| Hardening | 2–4 hari | OEM testing, accessibility, signed release documentation |

**Total rough order of magnitude:** 22–37 hari developer, contingent on device/OEM tests and key management implementation. Scope dapat dipangkas menjadi P0 dulu.

## 14. Release Gates / Open Decisions

1. Model & versi Android kedua HP, terutama HP istri dengan SIM target.
2. Apakah OTP boleh ditampilkan lengkap di APK suami? Default **tidak**; opt-in terpisah jika tetap dibutuhkan.
3. Apakah ada kebutuhan alert instan ketika APK tertutup? **Tidak dijamin tanpa FCM**. Jika wajib, keputusan no-FCM perlu ditinjau ulang.
4. Apakah tidak menggunakan database berarti **tanpa SQL** atau **tanpa semua penyimpanan eksternal**? Dokumen ini mengasumsikan *tanpa SQL*, tetapi tetap memakai Workers KV minimal.
5. Komitmen enkripsi perangkat-ke-perangkat dan skenario kehilangan/reinstall HP harus diputuskan sebelum implementasi.
6. Google Play kemungkinan membatasi SMS permissions untuk aplikasi bukan default SMS handler; MVP private sideload, bukan cara menghindari sistem izin Android.
7. Telegram archival optional hanya untuk event tertentu; tidak untuk menyimpan OTP plaintext atau riwayat lokasi keluarga secara default.

## 15. Referensi Resmi

- [Android Telephony.Sms.Intents](https://developer.android.com/reference/android/provider/Telephony.Sms.Intents)
- [Google Play SMS/Call Log permissions policy](https://support.google.com/googleplay/android-developer/answer/10208820)
- [Android WorkManager](https://developer.android.com/reference/androidx/work/PeriodicWorkRequest)
- [Android Background Location](https://developer.android.com/develop/sensors-and-location/permissions/background)
- [Android Geofencing](https://developer.android.com/develop/sensors-and-location/location/geofencing)
- [Cloudflare Workers](https://developers.cloudflare.com/workers/)
- [Cloudflare Workers KV consistency](https://developers.cloudflare.com/kv/concepts/how-kv-works/)
- [Cloudflare Workers KV limits](https://developers.cloudflare.com/kv/platform/limits/)
- [Cloudflare Cron Triggers](https://developers.cloudflare.com/workers/configuration/cron-triggers/)
- [Telegram Bot API](https://core.telegram.org/bots/api)

---

**Final recommended MVP:** Android Kotlin + Cloudflare Workers TypeScript/Hono + Workers KV encrypted transient events + Room local cache, no FCM, no SQL backend, no Telegram as required UI. Feature availability in background is best-effort by design.
