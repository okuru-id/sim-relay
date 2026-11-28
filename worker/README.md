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
Ada juga kartu **Kunci pasangan**: QR berisi kunci bergilir (hex-32, unik per tab,
berganti tiap 10 detik via `GET /v1/key?sid=…`), lengkap dengan teks kunci dan
tombol salin.
Halaman ini memanggil `GET /v1/health` (JSON `{ ok, ts }`) tiap 10 detik. Tidak ada data perangkat yang ditampilkan.

## Handshake

Headers: `x-device-id` (pengenal perangkat, untuk tagging socket di DO) dan
`x-key` (kunci bergilir hex-32 dari QR sesi halaman aktif; jendela berjalan + 1
sebelumnya diterima, dibandingkan timing-safe).
Auth ECDSA versi lama (`x-timestamp` + `x-signature`) sudah dihapus — APK lama
akan dapat 401 sampai diupdate.

Messages: client sends `event` / `ack` (JSON, ≤64 KB) and text `ping` (auto `pong`).
Server sends `presence {online, at}` and `peer_offline {event_id}`.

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
