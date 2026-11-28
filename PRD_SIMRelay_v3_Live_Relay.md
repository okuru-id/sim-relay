# PRD — SIMRelay v3 (Live Relay)

**Status:** Draft untuk validasi engineering
**Tanggal:** 28 November 2026
**Produk:** Satu APK Android (dipasang di dua perangkat) + Cloudflare Worker + satu Durable Object (memori saja)
**Distribusi:** Private signed APK (sideload), bukan Google Play pada MVP
**Constraint:** Tanpa FCM, tanpa VPS, tanpa database server, tanpa Workers KV, tanpa Telegram. Server **tidak menyimpan pesan**; penyimpanan hanya di masing-masing HP.

## 1. Ringkasan

SIMRelay menghubungkan dua perangkat milik orang yang saling percaya (keluarga, pasangan, rekan) untuk berbagi informasi secara sadar: SMS dari SIM tertentu, check-in GPS, SOS, baterai, konektivitas, dan geofence. Semua data tampil di dalam APK. Cloudflare Worker + Durable Object hanya menjadi **jembatan realtime** antar dua WebSocket; pesan diteruskan di memori dan tidak pernah ditulis ke storage server.

### Kasus utama

Pengguna A memiliki SIM yang dipasang di HP milik pengguna B (misalnya untuk memakai paket datanya). A tetap membutuhkan SMS/OTP dari nomor itu. SIMRelay meneruskan SMS **khusus SIM yang dipilih** dari HP B ke APK A, tanpa menyentuh SIM lain di HP B.

### Prinsip produk

1. **Visible in APK:** semua data dan status tampil di aplikasi.
2. **Explicit consent:** kedua perangkat memasang dan memasangkan (pairing) secara sadar; setiap kapabilitas punya toggle terpisah di perangkat sumber.
3. **Zero server storage:** server hanya meneruskan; outbox dan inbox ada di Room pada masing-masing HP.
4. **No FCM:** koneksi WebSocket dijaga oleh foreground service yang terlihat (notifikasi permanen).
5. **Privacy by design:** payload E2EE, server hanya melihat ciphertext, notifikasi lock screen tanpa isi sensitif.

## 2. Istilah dan Peran

| Istilah | Arti |
|---|---|
| **Perangkat** | Satu HP dengan APK SIMRelay. MVP mendukung tepat dua perangkat dalam satu **Pair**. |
| **Host SIM** | Perangkat yang secara fisik memegang SIM target dan membaca SMS masuknya. |
| **Pemilik SIM** | Perangkat yang menerima SMS dari SIM target. |
| **Sumber** | Perangkat yang mengirim suatu jenis data (SMS, lokasi, baterai, SOS). Consent selalu diatur di sumber. |
| **Penerima** | Perangkat yang menampilkan data dari sumber. |
| **Pasangan** | Perangkat lain dalam Pair. |

Peran bersifat **per fitur, bukan per orang**. Setiap perangkat bisa menjadi Host SIM, Pemilik SIM, atau keduanya, serta sumber/penerima untuk lokasi, SOS, dan status. Satu APK untuk semua peran.

## 3. Scope dan Prioritas

| ID | Fitur | Prioritas | Catatan |
|---|---|---|---|
| F01 | Pairing QR offline dua perangkat | P0 | Tukar public key + fingerprint, verifikasi kedua pihak |
| F02 | Seleksi dan verifikasi SIM target | P0 | Fail-closed jika SIM ambigu |
| F03 | SMS baru per SIM → Pemilik SIM | P0 | OTP di-mask default |
| F04 | Inbox/outbox lokal (Room) | P0 | Satu-satunya penyimpanan |
| F05 | Worker + Durable Object live relay | P0 | WebSocket, memori saja |
| F06 | Foreground service koneksi | P0 | Notifikasi permanen, auto-reconnect |
| F07 | Notifikasi lokal | P0 | Android 13+ `POST_NOTIFICATIONS` |
| F08 | Privacy Center / revoke / delete | P0 | Kontrol di perangkat |
| F09 | GPS check-in | P1 | Off by default; 15–120 menit atau manual |
| F10 | SOS | P1 | Aksi manual, prioritas tinggi |
| F11 | Low battery alert | P1 | Threshold 20%/10% anti-spam |
| F12 | SIM & network health | P1 | Last-known + indikator stale |
| F13 | Presence & missing check-in | P1 | Dihitung di HP penerima, bukan server |
| F14 | Geofencing | P2 | Opt-in per tempat |

**Out of scope MVP:** lebih dari dua perangkat, panggilan suara/video, kontrol jarak jauh, monitoring tersembunyi, root, membaca SMS lama, membalas SMS dari perangkat pasangan, tracking rute kontinu, rilis Google Play.

## 4. Arsitektur

```mermaid
flowchart LR
  A["APK Perangkat A<br/>Room: outbox + inbox"] <==>|WebSocket TLS| W["Cloudflare Worker"]
  B["APK Perangkat B<br/>Room: outbox + inbox"] <==>|WebSocket TLS| W
  W <--> DO["Durable Object 'pair'<br/>memori saja, tanpa storage API"]
```

| Komponen | Teknologi | Tanggung jawab |
|---|---|---|
| Android UI | Kotlin, Jetpack Compose, Material 3 | Home, SMS, Lokasi, Aktivitas, Pengaturan |
| Penyimpanan lokal | Room | Outbox, inbox, event, consent, kunci pasangan |
| Kunci | Android Keystore | Kunci tanda tangan perangkat, wrap kunci E2EE |
| Koneksi | Foreground service (`specialUse`) + OkHttp WebSocket | Koneksi permanen, ping, reconnect dengan backoff + jitter |
| Event lokal | BroadcastReceiver, WorkManager | SMS masuk, baterai, watchdog restart service |
| Geo | Fused Location Provider, GeofencingClient | Check-in dan geofence |
| Relay | Cloudflare Worker (TypeScript) + Durable Object | Auth, routing pesan antar dua socket, presence |

**Catatan Cloudflare:** Durable Object membutuhkan Worker biasa (Pages tidak mendukung). Gunakan **WebSocket Hibernation API** dan `setWebSocketAutoResponse` untuk ping agar DO tidak terus aktif dan tetap dalam free tier. DO **tidak memanggil** `ctx.storage`; state hanya socket yang terhubung.

## 5. Alur Data

### Pengiriman event (contoh SMS)

```mermaid
sequenceDiagram
  participant H as Host SIM
  participant D as Durable Object
  participant P as Pemilik SIM
  H->>H: SMS masuk, verifikasi SIM + consent
  H->>H: Mask OTP, enkripsi, simpan di outbox
  H->>D: event (ciphertext, event_id)
  alt Pemilik SIM terhubung
    D->>P: event
    P->>P: Verifikasi, dekripsi, simpan, dedupe
    P->>D: ack(event_id)
    D->>H: ack(event_id)
    H->>H: Hapus dari outbox
  else Pemilik SIM tidak terhubung
    D-->>H: peer_offline
    H->>H: Tetap di outbox
  end
  Note over D,H: Saat pasangan tersambung, D kirim presence(online) → H flush outbox
```

- Delivery **at least once**; penerima dedupe berdasarkan `event_id` (UUIDv7).
- Outbox dikirim ulang saat: menerima `presence(online)`, reconnect, atau watchdog periodik.
- Outbox kedaluwarsa per jenis event (lihat §6, Retensi); event kedaluwarsa ditandai `Expired` di UI pengirim.
- SMS: `SMS_RECEIVED_ACTION`, rekonstruksi multipart, `subscriptionId` dari extra intent. **Drop/fail-closed** bila SIM tidak pasti. Tidak membaca inbox lama, tidak log isi SMS.

### Presence

DO tahu socket mana yang terhubung. Saat satu perangkat connect/disconnect, DO mengirim `presence` ke pasangannya. Penerima mencatat `last_seen` secara lokal. Ini menggantikan heartbeat server dan Cron.

### Ekspektasi delivery

| Kondisi | Hasil |
|---|---|
| Kedua perangkat online | Event sampai ±1–3 detik |
| Penerima offline/mati | Event tertahan di outbox sumber, terkirim saat keduanya online |
| Sumber offline saat penerima kembali online | Tertunda sampai sumber online |
| Sumber rusak/reset sebelum terkirim | Event di outbox **hilang** (tidak ada cadangan server) |
| Service dimatikan OS/OEM | Watchdog WorkManager (≥15 menit) mencoba menyalakan ulang |

UI selalu menampilkan `Pasangan online/offline sejak …` dan status per event, bukan label realtime palsu.

### Protokol WebSocket

Endpoint tunggal: `GET /v1/ws` (upgrade). **URL relay tidak di-hardcode** di APK; diatur pengguna di halaman Pengaturan Koneksi (§7). Auth pada handshake: header `device_id`, `timestamp`, dan tanda tangan ECDSA P-256 atas `path + timestamp`; diterima bila jendela waktu ±60 detik dan public key ada di allowlist Worker.

| Pesan | Arah | Isi |
|---|---|---|
| `event` | sumber → DO → penerima | `event_id`, `type`, `created_at`, `expires_at`, `crypto_version`, `ciphertext` |
| `ack` | penerima → DO → sumber | `event_id[]` |
| `peer_offline` | DO → pengirim | `event_id` yang tidak bisa diteruskan |
| `presence` | DO → perangkat | `online` / `offline`, `at` |
| `ping`/`pong` | perangkat ↔ DO | Auto-response, tidak membangunkan DO |

Pesan di dalam socket juga ditandatangani perangkat (anti-pemalsuan di sisi penerima, independen dari server).

## 6. Keamanan dan Privasi

- **Tanpa monitoring tersembunyi:** ikon dan notifikasi "SIMRelay aktif" selalu terlihat; layar disclosure di kedua perangkat.
- **Consent scope terpisah:** `sms_target`, `location_checkin`, `geofencing`, `battery_health`, `sos`, `device_status`. Diatur di perangkat sumber; tidak bisa diaktifkan dari jarak jauh.
- **E2EE:** saat pairing, perangkat bertukar public key lewat QR dan memverifikasi fingerprint. Payload dienkripsi dengan **Tink HPKE** (X25519 + HKDF-SHA256 + AES-256-GCM). Jangan membuat primitif kripto sendiri.
- **Auth perangkat:** ECDSA P-256 di Android Keystore; Worker menyimpan allowlist dua public key sebagai **secret/env var** (konfigurasi, bukan storage data). Replay ditolak berdasarkan jendela waktu.
- **Pairing tanpa server state:** QR berisi public key + fingerprint perangkat. Setelah kedua perangkat saling memindai, admin mendaftarkan dua public key ke Worker via `wrangler secret put`. Re-pairing = ganti secret.
- **Revoke:** sumber berhenti mengirim seketika (lokal). Pencabutan akses server = hapus public key dari secret lalu redeploy.
- **OTP:** di-mask default sebelum enkripsi; OTP lengkap butuh opt-in berisiko tinggi + konfirmasi biometrik.
- **Retensi:** outbox SMS maks 24 jam, SOS 24 jam (label terlambat jelas), GPS 2 jam, status 1 jam, geofence 2 jam. Inbox lokal default 7 hari, bisa dihapus manual.
- **Notifikasi:** lock screen hanya label event; tanpa isi SMS, OTP, atau koordinat.
- **Logging server:** tidak ada log payload; hanya error teknis tanpa data pengguna.
- **SOS:** best effort; jika pasangan offline tampil "menunggu pasangan online". Tombol `Panggil layanan darurat` membuka dialer, tidak otomatis.

## 7. Layar

Navigasi: **Beranda / SMS / Lokasi / Aktivitas / Pengaturan**, tombol SOS menonjol di Beranda.

- **Beranda:** status koneksi saya, status pasangan (online/offline sejak), baterai, sinyal, GPS terakhir, jumlah outbox tertunda, kartu SOS.
- **SMS:** inbox SMS SIM target saja, dikelompokkan per hari, preview di-mask, label SIM. Badge `Tertunda`, `Terkirim`, `Gagal`, `Kedaluwarsa`.
- **Lokasi:** check-in terakhir (peta, umur, akurasi). Kontrol sumber: `Bagikan lokasi`, jadwal, `Check-in sekarang`, `Berhenti`. Penerima hanya bisa mengirim **permintaan check-in** yang harus disetujui sumber.
- **SOS:** tombol besar, hitung mundur 5 detik + Batal, lokasi opsional, status antrean jelas.
- **Aktivitas:** kategori SMS, Lokasi, SOS, Baterai, SIM & Jaringan, Geofence, Sistem; tandai dibaca.
- **Pengaturan Koneksi (halaman sendiri):**
  - `URL Relay` (contoh `wss://simrelay.<akun>.workers.dev/v1/ws`). Hanya `wss://`; `ws://` diizinkan khusus build debug untuk uji lokal.
  - `Device ID` (bisa diubah sebelum pairing) dan tampilan **public key perangkat** (teks + QR + tombol salin) untuk didaftarkan ke secret `DEVICE_KEYS` Worker.
  - Tombol `Tes koneksi`: mencoba handshake dan menampilkan hasil (`Terhubung`, `401 kunci belum terdaftar`, `Timeout`, `URL tidak valid`).
  - Status langsung: terhubung/terputus, terakhir terhubung, pasangan online/offline.
  - Disimpan di DataStore lokal; perubahan URL memutus koneksi lama lalu reconnect. URL relay juga ikut di QR pairing agar perangkat kedua terisi otomatis.
  - Onboarding pertama kali mengarah ke halaman ini sebelum pairing.
- **Pengaturan & Privasi:** QR pairing + fingerprint, toggle consent, `Jeda`, `Hapus pasangan`, `Hapus data lokal`, panduan baterai/Autostart per OEM.

## 8. Functional Requirements

| ID | Requirement | Acceptance |
|---|---|---|
| FR-01 | Pairing | Kedua perangkat memindai QR; fingerprint salah ditolak |
| FR-02 | Seleksi SIM | Hanya SIM target diteruskan; ambigu = tidak diteruskan |
| FR-03 | Receiver SMS | SMS baru + multipart direkonstruksi; SIM lain diabaikan |
| FR-04 | Enkripsi | Server dan jaringan hanya melihat ciphertext |
| FR-05 | Outbox | Bertahan setelah restart; dikirim ulang saat pasangan online |
| FR-06 | Zero server storage | DO tidak memakai storage API; restart DO tidak kehilangan data (data ada di HP) |
| FR-07 | Dedupe | `event_id` sama = satu record lokal |
| FR-08 | OTP privacy | Di-mask default di semua tempat termasuk lock screen |
| FR-09 | Koneksi persisten | Foreground service dengan notifikasi; reconnect otomatis dengan backoff |
| FR-10 | Presence | Status online/offline pasangan dan `sejak` tampil akurat |
| FR-11 | Notifikasi lokal | Hanya jika izin OS diberikan |
| FR-12 | Consent lokasi | Off default; sumber bisa mencabut tanpa izin pasangan |
| FR-13 | GPS check-in | Waktu, akurasi, dan kesegaran terlihat |
| FR-14 | SOS | Aksi eksplisit; status tertunda/gagal terlihat |
| FR-15 | Baterai | Maks 1 alert per threshold per siklus discharge |
| FR-16 | SIM/network health | Waktu ukur dan status unknown tampil, tidak dikarang |
| FR-17 | Geofencing | Entry/exit/dwell untuk area buatan pengguna; cooldown |
| FR-18 | Missing check-in | HP penerima memberi alert lokal bila pasangan offline > threshold (default 45 menit) |
| FR-19 | Revoke | Sumber berhenti seketika; perangkat yang dicabut ditolak server setelah redeploy |
| FR-20 | Expiry & delete | Outbox kedaluwarsa sesuai retensi; hapus lokal berfungsi |
| FR-21 | Pengaturan koneksi | URL relay diatur di halaman sendiri, tidak di-hardcode; `Tes koneksi` memberi hasil jelas; ganti URL langsung reconnect |

## 9. Aturan Fitur

- **GPS:** Fused Location Provider; `ACCESS_BACKGROUND_LOCATION` dengan penjelasan jelas. Fix lama tidak boleh dilabeli segar. Default interval 60 menit.
- **SOS:** prioritas tertinggi di outbox, dikirim pertama saat flush; bisa tanpa lokasi; tidak ditekan jam tenang.
- **Baterai:** broadcast baterai, tanpa polling; reset setelah > 30%.
- **SIM & jaringan:** SubscriptionManager, TelephonyCallback, ConnectivityManager. Status `SIM_CHANGED`, `SIM_UNKNOWN`, `NO_SERVICE`, `INTERNET_UNAVAILABLE`, `RELAY_AUTH_FAILED`, `OK`.
- **Geofencing:** GeofencingClient, radius awal 250 m, cooldown 5–10 menit, tanpa rekam rute.
- **Missing check-in:** dihitung di HP penerima dari `presence(offline)` + timer lokal; satu alert dan satu alert pulih per kejadian.
- **Foreground service:** tipe `specialUse` (tidak dibatasi 6 jam seperti `dataSync` di Android 15). Minta pengecualian optimasi baterai; tampilkan panduan Autostart untuk Xiaomi/Oppo/Vivo/Samsung. Ping tiap ±60 detik.

## 10. Non-Functional Requirements

| Area | Target |
|---|---|
| Latensi | ≤ 3 detik bila kedua perangkat online |
| Baterai | Konsumsi koneksi persisten diukur; target < 3%/hari tambahan |
| Biaya | Cloudflare free tier (Hibernation + auto-response ping) |
| Keamanan | TLS, tanda tangan perangkat, E2EE, replay window |
| Privasi | Tanpa analytics/ads SDK, tanpa log payload, consent per fitur |
| Aksesibilitas | Bahasa Indonesia, SOS besar, mode gelap/terang |
| Portabilitas | Backend deploy dengan Wrangler; Android hanya butuh HTTPS/WebSocket |

## 11. Acceptance Test

| Test | Expected |
|---|---|
| SMS ke SIM target, kedua online | Muncul sekali di Pemilik SIM dalam ≤ 3 detik |
| SMS ke SIM lain di Host SIM | Tidak pernah diteruskan |
| SIM diganti / metadata tidak ada | Forward berhenti sampai verifikasi ulang |
| OTP mode default | Di-mask di lokal, jaringan, dan notifikasi |
| Pemilik SIM offline 4 jam | Event tertahan di outbox; terkirim saat online, tanpa duplikat |
| Host SIM offline saat Pemilik online | Pemilik melihat "pasangan offline sejak …" |
| Restart/redeploy DO | Tidak ada data hilang; outbox dikirim ulang setelah reconnect |
| Service dimatikan OEM | Watchdog menyalakan ulang; UI menunjukkan jeda |
| SOS tanpa GPS | Terkirim atau terlihat tertunda |
| Fix GPS lama | Ditandai stale |
| Baterai 20%, 10% | Tepat satu alert per threshold per siklus |
| Geofence masuk ulang palsu | Cooldown mencegah banjir alert |
| Pasangan offline > 45 menit | Satu alert lokal; satu alert pulih saat kembali |
| Tanda tangan salah / timestamp kedaluwarsa | Handshake ditolak 401 |
| Public key dicabut | Koneksi ditolak setelah redeploy |
| Lock screen | Tanpa OTP, koordinat, atau isi SMS |
| URL relay salah / kunci belum terdaftar | `Tes koneksi` menampilkan `URL tidak valid` / `401`; app tidak crash |
| Ganti URL relay | Koneksi lama ditutup, koneksi baru dibuka tanpa restart app |
| Kedua perangkat reinstall | Pairing dan kunci baru; outbox lama tidak terbaca |

## 12. Rencana Delivery

| Fase | Perkiraan | Deliverable |
|---|---|---|
| Discovery hardware | 2–3 hari | Uji dual-SIM `SMS_RECEIVED`, foreground service & baterai di HP Host SIM |
| Worker + DO PoC | 2–3 hari | WebSocket auth, relay, ack, presence, hibernation |
| Android MVP | 5–8 hari | Pairing, SMS, outbox/inbox, service, notifikasi |
| Keamanan & resiliensi | 3–4 hari | E2EE Tink, reconnect, revoke, QA consent |
| Safety P1 | 4–6 hari | GPS, SOS, baterai, jaringan, missing check-in |
| P2 + hardening | 3–5 hari | Geofencing, uji OEM, aksesibilitas, dokumentasi release |

**Total kasar:** 19–29 hari developer.

## 13. Keputusan Terbuka

1. Model dan versi Android kedua perangkat, terutama Host SIM (uji foreground service dan konsumsi baterai).
2. Apakah OTP boleh tampil lengkap di Pemilik SIM? Default **tidak**.
3. Apakah risiko kehilangan outbox saat HP sumber rusak dapat diterima? Jika tidak, perlu titipan server (Durable Object storage) yang melanggar constraint zero storage.
4. Apakah perlu dukungan lebih dari dua perangkat? Desain DO mendukung, tetapi di luar MVP.
5. Google Play membatasi izin SMS; MVP sideload, bukan cara mengakali sistem izin Android.

## 14. Referensi

- [Android Telephony.Sms.Intents](https://developer.android.com/reference/android/provider/Telephony.Sms.Intents)
- [Android foreground service types](https://developer.android.com/develop/background-work/services/fgs/service-types)
- [Android Background Location](https://developer.android.com/develop/sensors-and-location/permissions/background)
- [Android Geofencing](https://developer.android.com/develop/sensors-and-location/location/geofencing)
- [Cloudflare Durable Objects WebSocket Hibernation](https://developers.cloudflare.com/durable-objects/best-practices/websockets/)
- [Cloudflare Workers](https://developers.cloudflare.com/workers/)
- [Google Tink HPKE](https://developers.google.com/tink)

---

**MVP final:** Android Kotlin + Room sebagai satu-satunya penyimpanan, Cloudflare Worker + Durable Object sebagai live relay WebSocket tanpa storage, tanpa FCM, tanpa KV, tanpa Telegram.
