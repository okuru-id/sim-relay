# SIMRelay Worker

Live WebSocket relay (Worker + one Durable Object, memory only, no storage).

```bash
npm install
npx wrangler secret put DEVICE_KEYS   # {"<deviceId>":"<base64 SPKI P-256>", "<deviceId2>":"..."}
npm run deploy                        # -> wss://simrelay.<account>.workers.dev/v1/ws
```

Local dev: put `DEVICE_KEYS='{...}'` in `.dev.vars`, then `npm run dev`.

## UI status

`GET /` menyajikan halaman status sederhana (HTML inline, tanpa build step, ikut tema terang/gelap):
indikator relay online, latensi, jam server, URL `wss://…/v1/ws` yang bisa disalin, dan ringkasan protokol.
Halaman ini memanggil `GET /v1/health` (JSON `{ ok, ts }`) tiap 10 detik. Tidak ada data perangkat yang ditampilkan.

Handshake headers: `x-device-id`, `x-timestamp` (ms, ±60s), `x-signature` = base64 ECDSA P-256/SHA-256
(DER or raw) over `GET /v1/ws\n<deviceId>\n<timestamp>`.

Messages: client sends `event` / `ack` (JSON, ≤64 KB) and text `ping` (auto `pong`).
Server sends `presence {online, at}` and `peer_offline {event_id}`.
