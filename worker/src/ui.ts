import qrcode from "qrcode-generator";

/** SVG QR berisi URL relay + kunci (format sama dengan QR undangan app), jadi app belum
 *  dikonfigurasi pun langsung terisi URL-nya saat scan. */
export function keyQrSvg(key: string, wsUrl: string): string {
  const qr = qrcode(0, "M");
  qr.addData(JSON.stringify({ t: "simrelay-join", v: 2, u: wsUrl, k: key }));
  qr.make();
  return qr.createSvgTag({ cellSize: 4, margin: 2, scalable: true });
}

/**
 * Halaman status sederhana untuk Worker relay: indikator hidup, QR kunci pasangan
 * (unik per tab, bergilir tiap 10 detik), dan info endpoint. HTML statis + fetch
 * /v1/health & /v1/key?sid=… oleh JS halaman.
 */
export function renderStatusPage(origin: string): string {
  const wsUrl = origin.replace(/^http/, "ws") + "/v1/ws";
  return `<!doctype html>
<html lang="id">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<meta name="robots" content="noindex" />
<title>SIMRelay · status relay</title>
<style>
  :root {
    --bg: #f8f6f0; --surface: #fff; --soft: #e9f5f2; --text: #13262a; --muted: #5d6b6e;
    --line: #e6e3da; --primary: #19b3a3; --primary-ink: #0d7d72; --ok: #2bb673;
    --ok-soft: #e3f6ea; --ok-ink: #1d8a52; --bad: #f26a55; --bad-soft: #fdeae6;
    --shadow: 0 6px 20px rgba(19, 38, 42, .06); color-scheme: light;
  }
  @media (prefers-color-scheme: dark) {
    :root {
      --bg: #0e1617; --surface: #172224; --soft: #183332; --text: #e7f0ef; --muted: #98a9aa;
      --line: #243436; --primary: #2cc7b6; --primary-ink: #5fdccd; --ok: #5fd391;
      --ok-soft: #173826; --ok-ink: #5fd391; --bad: #ff8a6b; --bad-soft: #3a1f1c;
      --shadow: none; color-scheme: dark;
    }
  }
  * { box-sizing: border-box; }
  body {
    margin: 0; min-height: 100vh; padding: 32px 16px 48px;
    background: var(--bg); color: var(--text);
    font: 15px/1.5 "Nunito", "Plus Jakarta Sans", system-ui, -apple-system, Roboto, sans-serif;
    display: flex; justify-content: center; align-items: flex-start;
  }
  main { width: 100%; max-width: 460px; }
  .brand { display: flex; align-items: center; gap: 10px; margin-bottom: 22px; }
  .logo { position: relative; width: 34px; height: 34px; border-radius: 10px; background: var(--primary); }
  .logo i { position: absolute; width: 6px; height: 16px; border-radius: 3px; background: #fff; }
  .logo i:first-child { left: 9px; top: 9px; }
  .logo i:last-child { right: 9px; top: 9px; }
  .brand b { display: block; font-size: 20px; font-weight: 900; letter-spacing: -.01em; }
  .brand small { color: var(--muted); font-size: 12px; font-weight: 700; letter-spacing: .08em; text-transform: uppercase; }
  h1 { font-size: 26px; line-height: 1.15; font-weight: 900; letter-spacing: -.02em; margin: 0 0 6px; }
  .sub { color: var(--muted); margin: 0 0 20px; }
  .card { background: var(--surface); border-radius: 18px; box-shadow: var(--shadow); padding: 18px; margin-bottom: 14px; }
  .status { display: flex; align-items: center; gap: 12px; }
  .dot { width: 12px; height: 12px; border-radius: 50%; background: var(--muted); flex: none; }
  .dot.on { background: var(--ok); box-shadow: 0 0 0 4px var(--ok-soft); }
  .dot.off { background: var(--bad); box-shadow: 0 0 0 4px var(--bad-soft); }
  .status b { display: block; font-size: 17px; font-weight: 800; }
  .status span { color: var(--muted); font-size: 13px; }
  .metrics { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; margin-top: 16px; }
  .metric { background: var(--soft); border-radius: 12px; padding: 10px 12px; }
  .metric small { display: block; color: var(--muted); font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: .06em; }
  .metric b { font-size: 16px; font-weight: 800; font-variant-numeric: tabular-nums; }
  h2 { font-size: 13px; font-weight: 800; text-transform: uppercase; letter-spacing: .08em; color: var(--muted); margin: 0 0 10px; }
  .qr-wrap { display: flex; justify-content: center; align-items: center; min-height: 202px; background: var(--soft); border-radius: 14px; padding: 16px; margin-bottom: 12px; }
  .qr-wrap svg { width: 170px; height: 170px; display: block; }
  .qr-ph { color: var(--muted); font-size: 13px; font-weight: 700; }
  .hint { color: var(--muted); font-size: 13px; line-height: 1.5; margin: 10px 0 0; }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 9px 0; border-top: 1px solid var(--line); }
  .row:first-of-type { border-top: 0; padding-top: 0; }
  .row span { color: var(--muted); font-size: 13px; }
  .row b { font-weight: 700; font-size: 13px; text-align: right; }
  code { font: 12.5px/1.45 ui-monospace, "SF Mono", Menlo, Consolas, monospace; word-break: break-all; color: var(--primary-ink); }
  .endpoint { display: flex; gap: 10px; align-items: center; background: var(--soft); border-radius: 12px; padding: 10px 12px; }
  .endpoint code { flex: 1; }
  button {
    font: inherit; font-size: 12px; font-weight: 800; color: var(--primary-ink);
    background: var(--surface); border: 0; border-radius: 9px; padding: 7px 11px; cursor: pointer;
  }
  button:active { transform: scale(.97); }
  footer { color: var(--muted); font-size: 12px; text-align: center; margin-top: 18px; }
  footer code { color: inherit; }
</style>
</head>
<body>
<main>
  <div class="brand">
    <span class="logo" aria-hidden="true"><i></i><i></i></span>
    <span><b>SIMRelay</b><small>Relay</small></span>
  </div>

  <h1>Status relay</h1>
  <p class="sub">Endpoint WebSocket untuk dua perangkat berpasangan.</p>

  <div class="card">
    <div class="status">
      <span class="dot" id="dot" aria-hidden="true"></span>
      <div>
        <b id="state">Memeriksa…</b>
        <span id="note">Menghubungi worker</span>
      </div>
    </div>
    <div class="metrics">
      <div class="metric"><small>Latensi</small><b id="latency">–</b></div>
      <div class="metric"><small>Jam server</small><b id="clock">–</b></div>
      <div class="metric"><small>Pemeriksaan</small><b id="checks">–</b></div>
    </div>
  </div>

  <div class="card">
    <h2>Kunci pasangan</h2>
    <div class="qr-wrap" role="img" aria-label="QR kunci pasangan"><span class="qr-ph">memuat…</span></div>
    <div class="endpoint">
      <code id="key">…</code>
      <button id="copy-key" type="button">Salin</button>
    </div>
    <p class="hint">Kunci <b>unik per halaman ini</b> dan berganti otomatis tiap 10 detik — scan langsung lalu hubungkan app. QR sudah berisi URL relay, jadi tidak perlu mengisi URL di app. Di app SIMRelay: <b>Koneksi → Pindai QR</b>.</p>
  </div>

  <div class="card">
    <h2>Endpoint</h2>
    <div class="endpoint">
      <code id="ws">${escapeHtml(wsUrl)}</code>
      <button id="copy" type="button">Salin</button>
    </div>
    <div class="row"><span>Protokol</span><b>WebSocket · kunci bergilir hex-32 (10 dtk)</b></div>
    <div class="row"><span>Header handshake</span><b><code>x-device-id · x-key</code></b></div>
    <div class="row"><span>Pesan diteruskan</span><b><code>event</code> · <code>ack</code></b></div>
    <div class="row"><span>Batas pesan</span><b>64 KB</b></div>
  </div>

  <footer>Pemeriksaan &amp; pembaruan kunci tiap 10 detik · <code>/v1/health</code> · <code>/v1/key</code></footer>
</main>
<script>
(() => {
  const dot = document.getElementById("dot");
  const state = document.getElementById("state");
  const note = document.getElementById("note");
  const latency = document.getElementById("latency");
  const clock = document.getElementById("clock");
  const checks = document.getElementById("checks");
  let count = 0;

  async function check() {
    const started = performance.now();
    try {
      const res = await fetch("/v1/health", { cache: "no-store" });
      const data = await res.json();
      if (!res.ok || !data.ok) throw new Error("HTTP " + res.status);
      const ms = Math.round(performance.now() - started);
      count++;
      dot.className = "dot on";
      state.textContent = "Relay online";
      note.textContent = "Worker merespons normal";
      latency.textContent = ms + " ms";
      clock.textContent = new Date(data.ts).toLocaleTimeString("id-ID");
      checks.textContent = count;
    } catch (err) {
      dot.className = "dot off";
      state.textContent = "Tidak terjangkau";
      note.textContent = String(err && err.message ? err.message : err);
      latency.textContent = "–";
      clock.textContent = "–";
    }
  }

  function bindCopy(btnId, sourceId) {
    document.getElementById(btnId).addEventListener("click", async (e) => {
      const btn = e.currentTarget;
      try {
        await navigator.clipboard.writeText(document.getElementById(sourceId).textContent);
        btn.textContent = "Tersalin";
      } catch {
        btn.textContent = "Gagal";
      }
      setTimeout(() => (btn.textContent = "Salin"), 1500);
    });
  }
  bindCopy("copy", "ws");
  bindCopy("copy-key", "key");

  const qrWrap = document.querySelector(".qr-wrap");
  const keyText = document.getElementById("key");
  const WINDOW_MS = 10000;
  // Sesi unik per tab halaman: dua browser menampilkan kunci yang berbeda.
  const sid = (() => {
    const b = crypto.getRandomValues(new Uint8Array(16));
    return Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
  })();

  async function refreshKey() {
    try {
      const res = await fetch("/v1/key?sid=" + sid, { cache: "no-store" });
      if (!res.ok) throw new Error("HTTP " + res.status);
      const data = await res.json();
      qrWrap.innerHTML = data.svg;
      keyText.textContent = data.key;
    } catch {} // pertahankan QR terakhir saat gagal sesaat
  }

  refreshKey(); // QR pertama secepatnya, tidak menunggu batas jendela
  // Segarkan tepat setelah batas jendela 10 detik, lalu tetap sejajar.
  (function scheduleKey() {
    setTimeout(async () => {
      await refreshKey();
      scheduleKey();
    }, WINDOW_MS - (Date.now() % WINDOW_MS) + 250);
  })();

  check();
  setInterval(check, 10000);
})();
</script>
</body>
</html>`;
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}
