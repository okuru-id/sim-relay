// App state + Rust core calls (see ../../README.md for the command list).
import { reactive, computed } from "vue";

const T = window.__TAURI__;
export const invoke = (cmd, args) => (T ? T.core.invoke(cmd, args) : Promise.reject("Tauri tidak tersedia"));

export const pref = {
  get: (k, d = "") => { try { return localStorage.getItem(k) ?? d; } catch { return d; } },
  set: (k, v) => { try { localStorage.setItem(k, v); } catch {} },
};

export const state = reactive({
  page: "home",
  status: {},
  messages: [], // { id, sender, body, sim, kind: "otp"|"info", at, unread }
  myName: "",
  scanning: false,
  myBatt: null,
  online: navigator.onLine,
  netType: navigator.connection?.effectiveType || "",
  toast: "",
  locations: {}, // device_id -> { lat, lon, acc, at } | { off, at }
  shareLocation: false,
  locEvery: 60, // check-in interval (minutes) while sharing
  shareStatus: true, // consent: battery + network to the group
  paused: false, // "Jeda": nothing shared until resumed
  statuses: {}, // device_id -> { batt, charging, net, signal, sim, bg_ok, maker, at }
  sent: [], // SMS this phone forwarded: { event_id, sender, body, at, status }
  places: [], // geofence places: { id, name, lat, lon, r }
  myId: "",
  openMsg: null, // SMS shown in the detail sheet
  dialog: null, // in-app confirm sheet: { title, text, ok, done }
  now: Date.now(), // ticks so "x menit lalu" stays fresh
});

// Other devices of the family group: [{ device_id, name, public_key, online, seen_at }].
export const members = computed(() => state.status.members || []);
export const memberName = (m) => m.name || m.device_id;
export const hasUnread = computed(() => state.messages.some((m) => m.unread));

/* ---------- helpers ---------- */
export function ago(ms) {
  if (!ms) return "belum pernah";
  const s = Math.max(0, (state.now - ms) / 1000);
  if (s < 60) return "baru saja";
  if (s < 3600) return `${Math.floor(s / 60)} menit lalu`;
  if (s < 86400) return `${Math.floor(s / 3600)} jam lalu`;
  return `${Math.floor(s / 86400)} hari lalu`;
}
export const hhmm = (ms) => new Date(ms).toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" });
const isOtp = (s) => /\b(otp|kode|code|verifikasi|verification)\b/i.test(s) || /\b\d{4,8}\b/.test(s);

let toastTimer;
// In-app replacement for window.confirm(); resolves true/false.
export function ask(title, text, ok) {
  return new Promise((resolve) => {
    state.dialog = { title, text, ok, done: (v) => { state.dialog = null; resolve(v); } };
  });
}

export function toast(msg) {
  state.toast = msg;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (state.toast = ""), 2600);
}

/* ---------- navigation ---------- */
export function go(page) {
  // "Baru" stays visible while the SMS list is open; messages count as read once the user leaves it.
  if (state.page === "sms" && page !== "sms") {
    state.messages.forEach((m) => (m.unread = false));
    invoke("mark_inbox_read").catch(() => {});
  }
  state.page = page;
  window.scrollTo(0, 0);
  document.body.scrollTo(0, 0); // desktop frame: the body is the scroller
}

/* ---------- theme: follows the system until the user picks one ---------- */
const mq = matchMedia("(prefers-color-scheme: dark)");
export const theme = reactive({ chosen: pref.get("theme"), system: mq.matches ? "dark" : "light" });
mq.addEventListener("change", () => (theme.system = mq.matches ? "dark" : "light"));
export const isDark = computed(() => (theme.chosen || theme.system) === "dark");
export function toggleTheme() {
  theme.chosen = isDark.value ? "light" : "dark";
  pref.set("theme", theme.chosen);
  document.documentElement.dataset.theme = theme.chosen;
}
if (theme.chosen) document.documentElement.dataset.theme = theme.chosen;

/* ---------- QR: camera scan + joining the group ---------- */
// Camera renders behind the (transparent) WebView; App.vue draws the viewfinder + cancel button.
const mobile = /Android|iPhone|iPad/i.test(navigator.userAgent);
export async function scanQr() {
  if (!mobile) return scanQrDesktop();
  const perm = await invoke("plugin:barcode-scanner|request_permissions");
  if (perm?.camera && perm.camera !== "granted") throw "Izin kamera ditolak";
  state.scanning = true;
  document.documentElement.classList.add("scanning");
  try {
    const r = await invoke("plugin:barcode-scanner|scan", { windowed: true, formats: ["QR_CODE"] });
    return r.content;
  } finally {
    state.scanning = false;
    document.documentElement.classList.remove("scanning");
  }
}
// Desktop: PC webcam via getUserMedia, decoded with jsQR; the <video> sits under App.vue's viewfinder.
let stopDesktopScan = null;
async function scanQrDesktop() {
  if (!navigator.mediaDevices?.getUserMedia) throw "Kamera tidak tersedia";
  let stream;
  try { stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment" } }); }
  catch { throw "Kamera tidak bisa dibuka (tidak ada kamera atau izin ditolak)"; }
  const { default: jsQR } = await import("jsqr");
  const video = Object.assign(document.createElement("video"), { srcObject: stream, muted: true, playsInline: true, className: "scan-video" });
  document.body.append(video);
  state.scanning = true;
  document.documentElement.classList.add("scanning");
  const cv = document.createElement("canvas");
  const ctx = cv.getContext("2d", { willReadFrequently: true });
  try {
    await video.play();
    return await new Promise((resolve, reject) => {
      stopDesktopScan = () => reject("cancelled");
      const tick = () => {
        if (!state.scanning) return;
        if (video.videoWidth) {
          cv.width = video.videoWidth; cv.height = video.videoHeight;
          ctx.drawImage(video, 0, 0);
          const r = jsQR(ctx.getImageData(0, 0, cv.width, cv.height).data, cv.width, cv.height);
          if (r?.data) return resolve(r.data);
        }
        setTimeout(tick, 150);
      };
      tick();
    });
  } finally {
    stopDesktopScan = null;
    stream.getTracks().forEach((t) => t.stop());
    video.remove();
    state.scanning = false;
    document.documentElement.classList.remove("scanning");
  }
}
export const cancelScan = () => (stopDesktopScan ? stopDesktopScan() : invoke("plugin:barcode-scanner|cancel").catch(() => {}));

/** Applies scanned/pasted QR text (status-page key or a member's invite) and joins. */
export async function applyQr(text) {
  await invoke("apply_qr", { text });
  toast("Bergabung ke grup…");
}

/* ---------- inbox (SQLite on the Rust side: persisted, deduped, acked there) ---------- */
// Inbox rows are SMS plus activity (SOS, battery, system, places); sim_label tells them apart.
const KINDS = { SOS: "sos", Baterai: "battery", Sistem: "system", Tempat: "place" };
export const isAlert = (m) => m.kind !== "otp" && m.kind !== "info";
const toMsg = (i) => ({ id: i.event_id, sender: i.sender, body: i.body, sim: i.sim_label, kind: KINDS[i.sim_label] || (isOtp(i.body) ? "otp" : "info"), at: i.at, unread: !i.read });
// Pull-to-refresh: reload status + inbox; if joined but offline, retry the connection (max ~5s).
export async function refresh() {
  const [st] = await Promise.all([invoke("get_status"), loadInbox()]);
  if (st.joined && !st.connected) {
    await Promise.race([invoke("test_connection").catch(() => {}), new Promise((r) => setTimeout(r, 5000))]);
  }
  state.status = await invoke("get_status");
  state.now = Date.now();
}

export async function loadInbox() {
  try { state.messages = (await invoke("list_inbox")).map(toMsg); } catch {}
  try { state.sent = await invoke("list_sent"); } catch {}
}
function onInboxNew(i) {
  if (state.messages.some((m) => m.id === i.event_id)) return;
  const m = toMsg(i);
  state.messages = [m, ...state.messages].sort((a, b) => b.at - a.at);
  if (m.kind === "sos") state.openMsg = m; // an emergency opens itself
}

/* ---------- boot ---------- */
export function boot() {
  setInterval(() => (state.now = Date.now()), 30_000);
  addEventListener("online", () => (state.online = true));
  addEventListener("offline", () => (state.online = false));
  navigator.getBattery?.().then((b) => {
    const upd = () => (state.myBatt = Math.round(b.level * 100));
    b.addEventListener("levelchange", upd);
    upd();
  }).catch(() => {});
  if (!T) return;
  invoke("get_status").then((s) => (state.status = s));
  T.event.listen("relay-status", (e) => {
    // Outbox changed = something forwarded/acked/expired: refresh the sent list's badges.
    if (e.payload.outbox !== state.status.outbox) invoke("list_sent").then((v) => (state.sent = v)).catch(() => {});
    state.status = e.payload;
  });
  T.event.listen("relay-message", (e) => {
    const m = e.payload;
    if (m.type === "event" && m.event_type === "test") toast("Event tes diterima");
    if (m.type === "welcome") toast("Berhasil bergabung ke grup");
    if (m.type === "error" && m.message) toast(m.message);
  });
  T.event.listen("inbox-new", (e) => onInboxNew(e.payload));
  // Left/switched group: drop the old members' status + location.
  T.event.listen("group-reset", () => {
    invoke("get_statuses").then((v) => (state.statuses = v)).catch(() => {});
    invoke("get_locations").then((l) => (state.locations = l)).catch(() => {});
  });
  T.event.listen("dev-status", (e) => (state.statuses = { ...state.statuses, [e.payload.device_id]: e.payload.status }));
  invoke("get_statuses").then((v) => (state.statuses = v)).catch(() => {});
  invoke("get_places").then((v) => (state.places = v)).catch(() => {});
  T.event.listen("location", (e) => (state.locations = { ...state.locations, [e.payload.device_id]: e.payload.loc }));
  invoke("get_locations").then((l) => (state.locations = l)).catch(() => {});
  loadInbox();
  invoke("get_settings").then((s) => {
    state.myName = s.name;
    state.myId = s.device_id;
    state.shareLocation = !!s.share_location;
    state.locEvery = s.loc_every_min || 60;
    state.shareStatus = s.share_status !== false;
    state.paused = !!s.paused;
    if (!s.relay_url) go("connection"); // onboarding: relay first
  }).catch(() => {});
}
