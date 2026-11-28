# PRD — SIMRelay v3 (Live Relay)

**Status:** Disesuaikan dengan implementasi (29 November 2026)
**Tanggal awal:** 28 November 2026
**Produk:** Satu app Tauri 2 (Rust core + UI Vue) untuk Android dan desktop Linux, + Cloudflare Worker + satu Durable Object
**Distribusi:** Private signed APK (sideload) dan paket `.deb`, bukan Google Play pada MVP
**Constraint:** Tanpa FCM, tanpa VPS wajib, tanpa database server, tanpa Workers KV, tanpa Telegram. Server **tidak menyimpan isi pesan**; isi pesan hanya ada di masing-masing perangkat.

## 1. Ringkasan

SIMRelay menghubungkan perangkat milik orang yang saling percaya (keluarga) untuk berbagi informasi secara sadar: SMS dari SIM tertentu, lokasi dan check-in, SOS, baterai, konektivitas, dan peringatan tempat. Semua data tampil di dalam app. Cloudflare Worker + Durable Object menjadi **jembatan realtime** antar WebSocket. Isi pesan dienkripsi ujung-ke-ujung dan tidak pernah ditulis ke storage server.

### Kasus utama

Pengguna A memiliki SIM yang dipasang di HP milik pengguna B (misalnya untuk memakai paket datanya). A tetap membutuhkan SMS/OTP dari nomor itu. SIMRelay meneruskan SMS **khusus SIM yang dipilih** dari HP B ke semua perangkat lain di grup, tanpa menyentuh SIM lain di HP B.

### Prinsip produk

1. **Visible in app:** semua data dan status tampil di aplikasi.
2. **Explicit consent:** setiap perangkat bergabung secara sadar lewat QR; tiap jenis data punya pengaturan di perangkat sumber.
3. **Zero message storage di server:** server hanya meneruskan; outbox dan inbox ada di SQLite masing-masing perangkat. Server hanya menyimpan data keanggotaan (lihat §6).
4. **No FCM:** koneksi WebSocket dijaga foreground service yang terlihat (notifikasi permanen).
5. **Privacy by design:** payload E2EE, server hanya melihat ciphertext, notifikasi lock screen tanpa isi sensitif.

## 2. Istilah dan Peran

| Istilah | Arti |
|---|---|
| **Perangkat** | Satu HP (atau PC desktop) dengan app SIMRelay. |
| **Grup** | Tiap scan QR halaman Worker membuat grup keluarga baru; anggota lain bergabung lewat QR undangan. Satu Worker bisa banyak grup, **jumlah perangkat per grup tidak dibatasi**. Scan QR baru saat masih di grup = keluar dari grup lama dulu. |
| **Perangkat utama** | Anggota paling awal bergabung. Tidak bisa dikeluarkan anggota lain selama online; saat offline (HP hilang, instalasi lama yang tidak sempat keluar) boleh dikeluarkan. Jika keluar, anggota tertua berikutnya menjadi utama. |
| **Host SIM** | Perangkat yang memegang SIM target dan membaca SMS masuknya. |
| **Penerima** | Semua perangkat lain di grup. |
| **Sumber** | Perangkat yang mengirim suatu jenis data (SMS, lokasi, baterai, SOS). Consent selalu diatur di sumber. |

Peran bersifat **per fitur, bukan per orang**. Satu app untuk semua peran. Versi desktop tidak punya GPS dan tidak membaca SMS. Ia menjadi penerima/penampil (peta, pesan, peringatan, notifikasi sistem), bisa mengirim SOS, dan melaporkan baterai laptop + Wi-Fi-nya sendiri. App desktop tetap berjalan di **system tray** saat jendela ditutup dan otomatis berjalan saat login.

## 3. Scope dan Status

| ID | Fitur | Prioritas | Status |
|---|---|---|---|
| F01 | Bergabung lewat QR (halaman Worker atau undangan anggota) | P0 | ✅ QR berisi URL relay + kunci; sidik jari kunci tampil untuk dicocokkan |
| F02 | Seleksi dan verifikasi SIM target (satu atau lebih) | P0 | ✅ Fail-closed; SIM hilang/diganti = SMS-nya berhenti diteruskan + status "Hilang" |
| F03 | SMS baru per SIM → semua anggota | P0 | ✅ Isi SMS (termasuk OTP) utuh, terenkripsi E2EE |
| F04 | Inbox/outbox lokal (SQLite) | P0 | ✅ |
| F05 | Worker + Durable Object live relay | P0 | ✅ WebSocket Hibernation |
| F06 | Foreground service koneksi | P0 | ✅ + watchdog 15 menit + pengecualian optimasi baterai |
| F07 | Notifikasi lokal | P0 | ✅ SMS, SOS, peringatan (Android + notifikasi sistem desktop) |
| F08 | Privasi: consent per fitur, Jeda, keluar/keluarkan, hapus data lokal | P0 | ✅ |
| F09 | Lokasi + check-in terjadwal | P1 | ✅ Off default; 15/30/60/120 menit (default 60) + "Check-in sekarang" |
| F10 | SOS | P1 | ✅ Hitung mundur 5 detik + Batal, tombol dialer 112 |
| F11 | Peringatan baterai | P1 | ✅ 20% / 10%, sekali per siklus |
| F12 | SIM & jaringan | P1 | ✅ Baterai, jenis jaringan, sinyal seluler/Wi-Fi, status SIM target; desktop melaporkan baterai laptop + Wi-Fi |
| F13 | Presence & missing check-in | P1 | ✅ Dihitung di perangkat penerima |
| F14 | Peringatan tempat (geofence) | P2 | ✅ Tiba/meninggalkan, dihitung dari check-in (tanpa dwell) |

**Out of scope MVP:** panggilan suara/video, kontrol jarak jauh, monitoring tersembunyi, root, membaca SMS lama, membalas SMS dari perangkat lain, tracking rute kontinu, rilis Google Play.

## 4. Arsitektur

```mermaid
flowchart LR
  A["App perangkat A<br/>SQLite: outbox + inbox"] <==>|WebSocket TLS| W["Cloudflare Worker"]
  B["App perangkat B…N<br/>SQLite: outbox + inbox"] <==>|WebSocket TLS| W
  W <--> DO["Durable Object 'pair'<br/>keanggotaan + undangan, tanpa isi pesan"]
```

| Komponen | Teknologi | Tanggung jawab |
|---|---|---|
| UI | Vue 3 (WebView Tauri) | Beranda, Pesan & Aktivitas, Lokasi, Profil (keselamatan, privasi, pengaturan) |
| Core | Rust (satu instance per proses) | Koneksi WebSocket, outbox/inbox, E2EE, peringatan, geofence |
| Penyimpanan lokal | SQLite (`rusqlite`) + file JSON kecil di direktori data app | Outbox, inbox, daftar SMS diteruskan, pengaturan, kunci, pin kunci anggota, tempat |
| Kunci | P-256, file di penyimpanan privat app (ikut Auto Backup Android) | Kunci perangkat untuk ECDH (E2EE) |
| Android shell | Kotlin | Foreground service `specialUse`, penerima SMS, lokasi (`LocationManager`), baterai/jaringan, notifikasi, watchdog `AlarmManager` |
| Desktop | Tauri (Linux, WebKitGTK) | Penerima/penampil; system tray (tutup = sembunyi), jalan otomatis saat login (`~/.config/autostart`), notifikasi sistem, pindai QR dengan kamera PC, status baterai/Wi-Fi dari `/sys`, zoom halaman dikunci |
| Relay | Cloudflare Worker (TypeScript) + Durable Object | Autentikasi, routing antar socket, presence, keanggotaan |

Android dan Rust bertukar data lewat file di direktori data app (`sms_spool/*.json`, `loc.json`, `dev.json`, `sims.json`, `sms_target.json`) dan lewat JNI untuk panggilan Rust → Kotlin.

**Catatan Cloudflare:** Durable Object memakai **WebSocket Hibernation API** dan auto-response `ping`/`pong` agar tetap di free tier. Relay juga bisa dijalankan di VM sendiri (Docker + workerd) di belakang reverse proxy TLS.

## 5. Alur Data

### Pengiriman event (contoh SMS)

```mermaid
sequenceDiagram
  participant H as Host SIM
  participant D as Durable Object
  participant P as Penerima (tiap anggota)
  H->>H: SMS masuk, cek SIM target + Jeda
  H->>H: Simpan di outbox (satu salinan per anggota)
  H->>D: event {event_id, to, c=ciphertext}
  alt Penerima terhubung
    D->>P: event + from
    P->>P: Dekripsi, simpan, dedupe
    P->>D: ack(event_id, to=H)
    D->>H: ack
    H->>H: Hapus salinan itu dari outbox, status "Terkirim"
  else Penerima tidak terhubung
    D-->>H: peer_offline
    H->>H: Tetap di outbox
  end
  Note over D,H: Saat anggota tersambung, D kirim daftar members → H flush outbox
```

- Delivery **at least once**; penerima dedupe berdasarkan `event_id` (timestamp ms + 64 bit acak).
- Outbox dikirim ulang saat menerima daftar `members` dengan anggota online, saat reconnect, dan saat event baru diantrekan. SOS dikirim lebih dulu.
- Outbox kedaluwarsa per jenis event (lihat §6, Retensi). SMS yang kedaluwarsa sebelum sampai ditandai `Kedaluwarsa` di daftar **Diteruskan** Host SIM.
- SMS: `SMS_RECEIVED_ACTION`, rekonstruksi multipart, `subscriptionId` dari extra intent. **Drop/fail-closed** bila SIM tidak pasti. Tidak membaca inbox lama, tidak log isi SMS.
- Data live (lokasi, status perangkat, permintaan lokasi) tidak diantrekan: dikirim hanya ke anggota yang sedang online.

### Presence

DO tahu socket mana yang terhubung. Setiap connect/disconnect/bergabung/dikeluarkan, DO mengirim `members {devices:[{device_id, name, public_key, online, seen_at, main}]}` ke semua socket. App menampilkan `Online` / `Offline · sejak …`.

### Ekspektasi delivery

| Kondisi | Hasil |
|---|---|
| Kedua perangkat online | Event sampai ±1–3 detik |
| Penerima offline/mati | Event tertahan di outbox sumber, terkirim saat keduanya online |
| Sumber offline saat penerima kembali online | Tertunda sampai sumber online |
| Sumber rusak/reset sebelum terkirim | Event di outbox **hilang** (tidak ada cadangan server) |
| Service dimatikan OS/OEM | Watchdog (alarm ±15 menit) menyalakan ulang; reboot/update app memulai ulang lewat `BootReceiver` |

### Protokol WebSocket

Endpoint tunggal: `GET /v1/ws` (upgrade). **URL relay tidak di-hardcode**; diisi otomatis dari QR atau diatur di halaman Pengaturan Koneksi (§7).

Autentikasi handshake (header):
- `x-device-id`: pengenal perangkat.
- `x-key`: kunci **gabung**, salah satu dari:
  - kunci bergilir dari QR halaman Worker (unik per tab, berganti tiap 10 detik);
  - kode undangan sekali pakai dari anggota (berlaku 10 menit).
  Gabung sukses → server mengirim `welcome {token}`.
- `x-token`: token perangkat dari `welcome`, dipakai untuk semua reconnect. Server hanya menyimpan **hash** token.
- `x-device-name`, `x-public-key`: ditampilkan ke anggota lain; public key dipakai untuk E2EE.

| Pesan | Arah | Isi |
|---|---|---|
| `event` | sumber → DO → penerima | `event_id`, `to`, `c` (ciphertext). Jenis (`sms`, `sos`, `battery`, `status`, `location`, `loc_req`) ada **di dalam** ciphertext |
| `ack` | penerima → DO → sumber | `event_id`, `to` |
| `peer_offline` | DO → pengirim | `event_id` yang tidak bisa diteruskan |
| `members` | DO → semua perangkat | daftar anggota + online/offline + perangkat utama |
| `invite` | perangkat ↔ DO | minta/terima kode undangan sekali pakai |
| `remove` | perangkat → DO | keluarkan anggota (id sendiri = keluar); socket-nya ditutup kode `4001` |
| `ping`/`pong` | perangkat ↔ DO | auto-response, tidak membangunkan DO |

## 6. Keamanan dan Privasi

- **Tanpa monitoring tersembunyi:** notifikasi "SIMRelay berjalan" selalu ada selama service aktif.
- **Consent di perangkat sumber**, tidak bisa diaktifkan dari jarak jauh:

  | Consent | Pengaturan di app | Default |
  |---|---|---|
  | SMS | pilihan SIM target (`Tidak meneruskan` = mati) | mati |
  | Lokasi + check-in | Berbagi Lokasi | mati |
  | Baterai & sinyal (termasuk peringatan baterai) | Bagikan baterai & sinyal | aktif |
  | Semua di atas | **Jeda semua berbagi** (SOS tetap bisa) | tidak dijeda |

- **E2EE:** tiap perangkat punya kunci P-256.
  - **Enkripsi:** kunci simetris = HKDF-SHA256 dari ECDH statis antara kunci pengirim dan kunci penerima. Isi event dienkripsi AES-256-GCM, dengan AAD = `event_id|from|to`. Semuanya memakai pustaka RustCrypto (`p256`, `hkdf`, `aes-gcm`); tidak ada primitif kripto buatan sendiri.
  - **Keaslian:** hanya pemilik kunci pengirim yang bisa membuat ciphertext yang lolos dekripsi, jadi relay tidak bisa memalsukan, mengalihkan ke perangkat lain, atau mengubah label pesan.
  - **Event ditolak:** event tanpa enkripsi atau yang gagal didekripsi dibuang tanpa ack.
- **Verifikasi kunci:**
  - **Pin pertama:** public key anggota di-pin saat pertama terlihat (*trust on first use*).
  - **Cocokkan manual:** tiap perangkat menampilkan sidik jari kuncinya sendiri dan kunci anggota (`XXXX XXXX XXXX`) untuk dicocokkan langsung.
  - **Kunci berubah:** jika relay kemudian melaporkan kunci berbeda, perangkat itu ditandai **Kunci berubah** dan pertukaran pesan dengannya dihentikan sampai ia dikeluarkan lalu diundang ulang.
- **Keanggotaan di server:** DO menyimpan seed kunci gabung, daftar anggota (nama, public key, **hash** token, `seen_at`) dan hash kode undangan aktif. Isi pesan tidak pernah disimpan.
- **Pasang ulang (Android):** keanggotaan grup (URL relay, device id, token), kunci perangkat, pin kunci anggota, SIM target, tempat, dan riwayat ikut **Android Auto Backup** ke akun Google (terenkripsi oleh Android). Saat app dipasang ulang, data dipulihkan otomatis sehingga HP langsung tersambung ke grup yang sama dengan kunci yang sama. Syarat: Cadangan Google aktif di HP dan APK ditandatangani dengan kunci yang sama. Juga berlaku untuk pindah HP (device transfer). Di desktop, data ada di `~/.local/share/app.simrelay/` dan tidak tersentuh saat paket di-uninstall/pasang ulang; pindah PC = salin folder itu.
- **Revoke:** anggota mana pun bisa mengeluarkan anggota lain (kecuali perangkat utama); token anggota itu langsung tidak berlaku dan socket-nya ditutup. Perangkat yang dikeluarkan harus memindai QR lagi.
- **OTP:** tampil utuh di app penerima (keputusan pengguna). Isi SMS hanya bisa dibaca anggota grup karena E2EE; notifikasi dan lock screen tetap tanpa isi SMS.
- **Retensi:**

  | Data | Lama disimpan |
  |---|---|
  | Outbox SMS dan SOS | maks 24 jam |
  | Outbox peringatan baterai | 1 jam |
  | Lokasi dan status perangkat | tidak diantrekan (live) |
  | Inbox lokal dan daftar Diteruskan | 7 hari, bisa dihapus manual |

- **Notifikasi:** lock screen hanya label ("SMS baru dari SIM target", "Peringatan baru"); tanpa isi SMS, OTP, atau koordinat. SOS tampil penuh agar segera terlihat.
- **Logging server:** tidak ada log payload.
- **SOS:** best effort; jika anggota offline, SOS diantrekan dan app menampilkan "diantrekan, terkirim saat tersambung". Tombol `Panggil layanan darurat (112)` membuka dialer, tidak menelepon otomatis.

## 7. Layar

Navigasi: **Beranda / SMS / Lokasi / Profil**. Desktop memakai bingkai mirip ponsel dengan tombol tema, notifikasi, minimalkan, dan tutup di bilah atas.

- **Beranda:**
  - status koneksi saya;
  - kartu anggota yang bisa digeser (sentuh, drag mouse, atau geser dua jari di touchpad), dengan online/offline sejak, baterai, dan jaringan/sinyal (`–` bila belum ada laporan, tidak dikarang; laporan lebih dari 30 menit ditampilkan redup dengan umurnya);
  - SMS terbaru dan ringkasan keluarga.
- **Pesan & Aktivitas (tab SMS):**
  - inbox SMS SIM target (OTP utuh), label SIM, dan badge `Baru`;
  - kotak cari + tombol filter (menu: `Semua`, `OTP`, `Info`, `Peringatan`, `Diteruskan`);
  - **`Peringatan`** untuk aktivitas: SOS, baterai, anggota offline/online lagi, tiba/meninggalkan tempat;
  - **`Diteruskan`** (khusus Host SIM): SMS yang dikirim HP ini dengan badge `Tertunda` / `Terkirim` / `Kedaluwarsa`.
- **Lokasi:**
  - peta OpenStreetMap (OpenFreeMap, terang/gelap);
  - pin tiap anggota dan titik HP ini;
  - umur dan akurasi lokasi; lokasi lebih dari 2 jam diberi label "lokasi lama";
  - kontrol sumber: `Bagikan lokasi HP ini`, interval check-in, `Check-in sekarang`, `Matikan berbagi lokasi`;
  - permintaan lokasi terbaru ke anggota; anggota yang sedang berbagi otomatis menjawab dengan fix baru, karena persetujuannya adalah toggle Berbagi Lokasi itu sendiri;
  - menu **Tempat** untuk peringatan tiba/meninggalkan;
  - kartu info dan alat peta bisa diciutkan.
- **Profil:**
  - **Keamanan:** SOS (hitung mundur 5 detik) dan tombol 112.
  - **Status keselamatan:** baterai, jaringan, SIM target, Berbagi Lokasi, relay.
  - **Privasi & Berbagi:** baterai & sinyal, Jeda semua berbagi, Tetap berjalan di latar (Android: pengecualian baterai + panduan Mulai otomatis per merek), Jalankan saat login (desktop).
  - **Pengaturan:** Perangkat Keluarga, Pengaturan Koneksi.
- **Perangkat Keluarga:**
  - daftar anggota, termasuk perangkat utama dan sidik jari kunci;
  - QR undangan sekali pakai (berlaku 10 menit);
  - pindai QR / tempel kode;
  - keluarkan anggota, keluar dari grup.
- **Pengaturan Koneksi:**
  - `URL Relay`: hanya `wss://`; `ws://` khusus build debug. Terisi otomatis saat memindai QR Worker atau undangan.
  - `Device ID` dan nama perangkat.
  - Tombol `Tes koneksi`: hasil `Terhubung`, `401 …`, `Timeout`, `URL tidak valid`.
  - Status terhubung/terputus.
  - Tombol `Pindai QR untuk menyambung`, input kunci manual, dan `Putuskan`.
  - Pilihan **SIM yang diteruskan** (bisa lebih dari satu; `Tidak meneruskan` = mati).
  - Onboarding pertama kali mengarah ke halaman ini.

## 8. Functional Requirements

| ID | Requirement | Acceptance |
|---|---|---|
| FR-01 | Bergabung | QR Worker/undangan mengisi URL + kunci dan bergabung; kunci kedaluwarsa ditolak 401 |
| FR-02 | Seleksi SIM | Hanya SIM yang dipilih (satu atau lebih) diteruskan; ambigu atau SIM hilang = tidak diteruskan |
| FR-03 | Receiver SMS | SMS baru + multipart direkonstruksi; SIM lain diabaikan |
| FR-04 | Enkripsi | Relay dan jaringan hanya melihat `event_id`, `to`, dan ciphertext |
| FR-05 | Outbox | Bertahan setelah restart; dikirim ulang saat anggota online |
| FR-06 | Zero message storage | DO tidak menyimpan isi pesan; restart DO tidak kehilangan pesan (data ada di perangkat) |
| FR-07 | Dedupe | `event_id` sama = satu record lokal |
| FR-08 | OTP privacy | OTP utuh hanya di dalam app; notifikasi dan lock screen tanpa isi SMS |
| FR-09 | Koneksi persisten | Foreground service + notifikasi; reconnect otomatis dengan backoff + jitter |
| FR-10 | Presence | Status online/offline anggota dan `sejak` tampil akurat |
| FR-11 | Notifikasi lokal | Hanya jika izin OS diberikan |
| FR-12 | Consent lokasi | Off default; sumber bisa mencabut tanpa izin anggota lain |
| FR-13 | Check-in | Waktu, akurasi, dan kesegaran terlihat; interval 15–120 menit |
| FR-14 | SOS | Aksi eksplisit dengan hitung mundur; status diantrekan terlihat |
| FR-15 | Baterai | Maks 1 peringatan per threshold per siklus discharge |
| FR-16 | SIM/jaringan | Waktu laporan dan status unknown tampil, tidak dikarang |
| FR-17 | Tempat | Tiba/meninggalkan tempat buatan pengguna; cooldown 10 menit |
| FR-18 | Missing check-in | Perangkat penerima memberi satu peringatan bila anggota offline > 45 menit, dan satu saat kembali |
| FR-19 | Revoke | Anggota yang dikeluarkan langsung ditolak server (token tidak berlaku) |
| FR-20 | Expiry & delete | Outbox kedaluwarsa sesuai retensi; hapus data lokal berfungsi |
| FR-21 | Pengaturan koneksi | URL tidak di-hardcode; `Tes koneksi` memberi hasil jelas; ganti URL langsung reconnect |
| FR-22 | Verifikasi kunci | Sidik jari tampil; kunci anggota yang berubah ditandai dan diblokir |

## 9. Aturan Fitur

- **Lokasi:**
  - `LocationManager` (fused/GPS/network) memberi satu fix per check-in;
  - izin `ACCESS_BACKGROUND_LOCATION` diminta dengan penjelasan;
  - fix lama tidak boleh dilabeli segar;
  - interval default 60 menit.
- **SOS:**
  - prioritas tertinggi di outbox, dikirim pertama saat flush;
  - bisa tanpa lokasi;
  - membawa lokasi terakhir hanya jika Berbagi Lokasi aktif.
- **Baterai:**
  - status dibaca tiap menit dari broadcast baterai (sticky), tanpa receiver permanen;
  - dikirim saat berubah atau minimal tiap 15 menit;
  - peringatan di 20% dan 10% saat tidak mengisi daya; reset setelah > 30%.
- **SIM & jaringan:**
  - jenis jaringan (`Wi-Fi`/`Seluler`/`Offline`) dan level sinyal 0–4;
  - status SIM target: `OK` / `Hilang` / tidak dipilih.
- **Tempat:**
  - dihitung di perangkat penerima dari fix anggota, sehingga tidak perlu izin tambahan di HP sumber;
  - radius 250 m;
  - fix dengan akurasi lebih buruk dari radius diabaikan;
  - fix pertama hanya dicatat;
  - cooldown 10 menit;
  - tanpa rekam rute.
- **Missing check-in:** dihitung di perangkat penerima dari `seen_at` anggota, hanya saat perangkat itu sendiri terhubung.
- **Foreground service:**
  - tipe `specialUse` (tidak dibatasi 6 jam seperti `dataSync` di Android 15);
  - pengecualian optimasi baterai diminta dari Profil, dengan panduan Mulai otomatis untuk Xiaomi/Oppo/Realme/Vivo/Samsung;
  - ping tiap ±50 detik.
- **Build release:** R8 aktif. Class Kotlin yang dipanggil Rust lewat JNI dan ML Kit (pemindai QR) wajib di-*keep* (`proguard-rules.pro`), karena kegagalannya diam-diam.

## 10. Non-Functional Requirements

| Area | Target |
|---|---|
| Latensi | ≤ 3 detik bila kedua perangkat online |
| Baterai | Target < 3%/hari tambahan (**belum diukur**) |
| Biaya | Cloudflare free tier (Hibernation + auto-response ping) |
| Keamanan | TLS, token per perangkat, E2EE dengan pin kunci |
| Privasi | Tanpa analytics/ads SDK, tanpa log payload, consent per fitur |
| Aksesibilitas | Bahasa Indonesia, SOS besar, mode gelap/terang |
| Portabilitas | Backend deploy dengan Wrangler atau Docker (workerd); app Android + Linux |

## 11. Acceptance Test

| Test | Expected | Status |
|---|---|---|
| SMS ke SIM target, kedua online | Muncul sekali di penerima dalam ≤ 3 detik | ✅ uji otomatis dua perangkat (`cargo test -- --ignored e2e`) |
| SMS ke SIM lain di Host SIM | Tidak pernah diteruskan | ✅ |
| SIM diganti / metadata tidak ada | Forward SIM itu berhenti; status SIM target "Hilang" | ✅ logika (`sub_id` harus ada di daftar SIM terpilih) |
| OTP | Utuh di app penerima; jaringan/relay hanya melihat ciphertext; notifikasi tanpa isi | ✅ uji dua perangkat |
| Penerima offline 4 jam | Event tertahan; terkirim saat online, tanpa duplikat | ✅ logika; belum diuji 4 jam |
| Relay mencoba membaca/memalsukan event | Relay hanya melihat ciphertext; event palsu dibuang | ✅ unit test kripto |
| Restart/redeploy DO | Tidak ada pesan hilang; outbox dikirim ulang setelah reconnect | ✅ logika |
| Service dimatikan OEM | Watchdog menyalakan ulang | ⚠️ alarm terdaftar; perlu uji di HP OEM |
| SOS tanpa GPS | Terkirim atau terlihat diantrekan | ✅ logika |
| Fix lama | Diberi label "lokasi lama" | ✅ |
| Baterai 20%, 10% | Tepat satu peringatan per threshold per siklus | ✅ logika; perlu uji di HP |
| Tempat: masuk ulang palsu | Cooldown mencegah banjir peringatan | ✅ logika |
| Anggota offline > 45 menit | Satu peringatan; satu saat kembali | ✅ logika |
| Kunci gabung salah / kedaluwarsa | Handshake ditolak 401 | ✅ |
| Anggota dikeluarkan | Koneksi ditutup dan ditolak | ✅ |
| Kunci anggota berubah | Ditandai "Kunci berubah", pesan dihentikan | ✅ |
| Lock screen | Tanpa OTP, koordinat, atau isi SMS | ✅ |
| URL relay salah | `Tes koneksi` menampilkan `URL tidak valid`; app tidak crash | ✅ |
| Ganti URL relay | Koneksi lama ditutup, koneksi baru dibuka tanpa restart app | ✅ |
| Hapus lalu pasang ulang APK | Langsung tersambung ke grup yang sama, kunci sama | ⚠️ backup berhasil (`bmgr backupnow`); restore belum diuji |
| Desktop: tutup jendela / login ulang | App tetap di tray; berjalan otomatis setelah login | ⚠️ ter-build; belum diuji setelah install |

## 12. Sisa Pekerjaan

| Item | Catatan |
|---|---|
| Kunci perangkat di Android Keystore | Saat ini file di penyimpanan privat app |
| Pengukuran konsumsi baterai | Target < 3%/hari belum diukur |
| Uji OEM (Xiaomi/Oppo/Vivo) | Watchdog dan panduan Mulai otomatis belum diuji di HP tersebut |
| Dwell geofence | Hanya tiba/meninggalkan |
| Klik notifikasi desktop | Notifikasi muncul, tapi belum membuka jendela saat diklik (buka lewat tray) |

## 13. Keputusan

1. **Platform:** Tauri 2 (Rust + Vue) untuk Android dan Linux, bukan Kotlin/Compose + Room. Penyimpanan lokal SQLite.
2. **Grup keluarga, banyak perangkat** (bukan tepat dua). Scan QR halaman Worker = grup baru; banyak grup per deployment.
3. **Autentikasi:** kunci gabung bergilir/undangan + token per perangkat, bukan allowlist public key di secret Worker. Tidak perlu `wrangler secret put` untuk menambah perangkat.
4. **Server menyimpan keanggotaan** (bukan pesan) di Durable Object storage, agar undangan, revoke, dan perangkat utama bisa bekerja.
5. **E2EE** memakai ECDH statis + HKDF + AES-GCM (RustCrypto) dengan pin kunci, bukan Tink HPKE (tidak tersedia di Rust core).
6. **OTP ditampilkan utuh** (keputusan pengguna, 29 Nov 2026), menggantikan sensor `******`. Perlindungan bergantung pada E2EE dan notifikasi tanpa isi.
7. **Kehilangan outbox saat HP sumber rusak** diterima (tanpa titipan pesan di server).
8. **Permintaan lokasi** dijawab otomatis hanya bila Berbagi Lokasi aktif; toggle itu adalah persetujuan sumber.
9. **Geofence** dihitung di perangkat penerima dari check-in, bukan `GeofencingClient` di sumber.
10. Google Play membatasi izin SMS; MVP sideload, bukan cara mengakali sistem izin Android.

## 14. Referensi

- [Android Telephony.Sms.Intents](https://developer.android.com/reference/android/provider/Telephony.Sms.Intents)
- [Android foreground service types](https://developer.android.com/develop/background-work/services/fgs/service-types)
- [Android Background Location](https://developer.android.com/develop/sensors-and-location/permissions/background)
- [Cloudflare Durable Objects WebSocket Hibernation](https://developers.cloudflare.com/durable-objects/best-practices/websockets/)
- [Cloudflare Workers](https://developers.cloudflare.com/workers/)
- [Tauri 2](https://v2.tauri.app/)
- [RustCrypto AEADs](https://github.com/RustCrypto/AEADs)

---

**MVP final:** App Tauri (Android + Linux) dengan SQLite sebagai satu-satunya penyimpanan pesan; Cloudflare Worker + Durable Object sebagai live relay WebSocket tanpa penyimpanan pesan; E2EE ujung-ke-ujung; tanpa FCM, tanpa KV, tanpa Telegram.
