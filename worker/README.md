# SIMRelay Worker

Live WebSocket relay (Worker + one Durable Object).

```bash
npm install
npm run deploy                        # -> wss://simrelay.<account>.workers.dev/v1/ws
```

Tanpa setup secret: seed acak (hex-32) dibuat otomatis di DO storage saat pertama
diakses. Tiap buka halaman `GET /` membuat sesi sendiri (`sid` acak dari JS halaman);
kunci pasangan **bergilir** tiap 10 detik dan diturunkan sebagai
`SHA-256(seed:sid:window)[0..16]` hex. Karena `sid` berbeda per tab/browser,
dua browser menampilkan QR yang berbeda. Halaman mengambil kunci baru dari
`GET /v1/key?sid=…` setiap jendela.

Handshake menerima kunci dari sesi halaman yang masih aktif (halaman meminta kunci
dalam 30 detik terakhir), untuk jendela berjalan atau satu jendela sebelumnya
(jeda scan→connect) — kunci hasil scan valid maksimal ±20 detik dan mati bersama
sesi halamannya.

Local dev: `npm run dev` (seed dibuat otomatis juga). Secret `DEVICE_KEYS` versi lama
tidak dipakai lagi dan boleh dihapus (`wrangler secret delete DEVICE_KEYS`).

## UI status

`GET /` menyajikan halaman status sederhana (HTML inline, tanpa build step, ikut tema terang/gelap):
indikator relay online, latensi, jam server, URL `wss://…/v1/ws` yang bisa disalin, dan ringkasan protokol.
Ada juga kartu **Kunci pasangan**: QR berisi URL relay + kunci bergilir
(`{"t":"simrelay-join","v":2,"u":"wss://…/v1/ws","k":<hex-32>}`, sama dengan QR undangan app;
kunci unik per tab, berganti tiap 10 detik via `GET /v1/key?sid=…`), lengkap dengan teks kunci dan
tombol salin. Di belakang reverse proxy TLS, URL di QR memakai `wss://` bila proxy mengirim `x-forwarded-proto: https`.
Halaman ini memanggil `GET /v1/health` (JSON `{ ok, ts }`) tiap 10 detik. Tidak ada data perangkat yang ditampilkan.

## Handshake (grup keluarga, banyak perangkat)

Satu deployment bisa banyak grup: tiap scan QR halaman membuat grup baru (satu Durable Object per grup), QR undangan bergabung ke grup pengundang. Token berbentuk `<gid>.<rahasia>` (token lama tanpa gid = grup awal `pair`). Header:
- `x-device-id` — pengenal perangkat (`[A-Za-z0-9_-]{1,64}`), dipakai sebagai tag socket.
- `x-token` — token perangkat dari `welcome` sebelumnya; dipakai untuk semua reconnect.
- `x-key` — kunci **gabung**: kunci bergilir dari QR halaman `/` (jendela berjalan + 1 sebelumnya),
  atau kode undangan sekali pakai dari perangkat anggota (berlaku 10 menit).
  Gabung sukses → server mengirim `{"type":"welcome","token"}` lebih dulu.
- `x-device-name` (URI-encoded), `x-public-key` — opsional, ditampilkan ke anggota lain.

DO menyimpan seed kunci, daftar anggota (`member:<id>` → nama, public key, **hash** token,
`seen_at`) dan undangan aktif (`invite:<sha256(code)>` → kedaluwarsa). Isi pesan tidak pernah disimpan.

## Pesan

Klien → server (JSON ≤ 64 KB, plus teks `ping` → `pong` otomatis):
- `event` — `to` opsional: satu perangkat; tanpa `to` = semua anggota lain yang online.
  App mengirim `{type, event_id, to, c}`: `c` = ciphertext E2EE (lihat `app/README.md`); relay tidak bisa membacanya.
- `ack` — wajib `to` (= `from` event yang di-ack).
- `invite` — minta kode undangan → balasan `{"type":"invite","code","expires_at"}`.
- `remove {device_id}` — keluarkan anggota (id sendiri = keluar); socket-nya ditutup kode `4001`.
  **Perangkat utama** (anggota dengan `joined_at` paling awal) hanya bisa keluar sendiri; anggota lain
  yang mencoba mengeluarkannya mendapat `{"type":"error","message"}`. Jika perangkat utama keluar,
  anggota tertua berikutnya otomatis menjadi utama.

Server → klien:
- `event` / `ack` yang diteruskan apa adanya + `from` (diisi server).
- `members {devices:[{device_id,name,public_key,online,seen_at,main}], you_main, at}` — dikirim ke semua socket
  setiap ada yang connect, disconnect, bergabung, atau dikeluarkan (tidak termasuk penerimanya sendiri).
- `peer_offline {event_id, to}` — event tidak punya penerima online (pengirim tetap menyimpannya di outbox).

## Deploy ke VM sendiri (Docker)

Kode 100% kompatibel workerd (runtime Workers open-source, dibundel dengan wrangler)
— dijalankan di container tanpa perubahan kode, lengkap dengan Durable Object + storage:

```bash
cd worker
docker compose up -d --build      # relay hidup di http://127.0.0.1:8787
docker compose logs -f            # ikuti log
docker compose down               # berhenti (volume relay-data tetap)
```

- `GET /v1/health` untuk cek hidup; `GET /` halaman status + QR kunci pasangan.
- State DO (seed kunci, member + token, sesi halaman) persist di volume `relay-data`.
  **Hapus volume = semua perangkat harus join ulang via QR baru.**
- Port di-bind ke `127.0.0.1` karena wajib lewat reverse proxy TLS — klien Rust hanya
  menerima `wss://` ( Tanpa TLS: `ws://` hanya untuk build debug). Contoh Caddy di VM yang sama:

  ```
  relay.example.com {
      reverse_proxy 127.0.0.1:8787
  }
  ```

  Caddy otomatis HTTPS + mendukung WebSocket. Setelah itu isi relay_url di app
dengan `wss://relay.example.com/v1/ws`.
