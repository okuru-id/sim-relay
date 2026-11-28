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
  myName: pref.get("myName"),
  peerName: pref.get("peerName"),
  myBatt: null,
  online: navigator.onLine,
  netType: navigator.connection?.effectiveType || "",
  toast: "",
  now: Date.now(), // ticks so "x menit lalu" stays fresh
});

export const peerLabel = computed(() => state.peerName || "HP Pasangan");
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
export const maskOtp = (s) => s.replace(/\b\d{4,8}\b/g, "******"); // PRD: OTP masked by default

let toastTimer;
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

/* ---------- inbox (SQLite on the Rust side: persisted, deduped, acked there) ---------- */
const toMsg = (i) => ({ id: i.event_id, sender: i.sender, body: i.body, sim: i.sim_label, kind: isOtp(i.body) ? "otp" : "info", at: i.at, unread: !i.read });
export async function loadInbox() {
  try { state.messages = (await invoke("list_inbox")).map(toMsg); } catch {}
}
function onInboxNew(i) {
  if (state.messages.some((m) => m.id === i.event_id)) return;
  state.messages = [toMsg(i), ...state.messages].sort((a, b) => b.at - a.at);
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
  T.event.listen("relay-status", (e) => (state.status = e.payload));
  T.event.listen("relay-message", (e) => {
    if (e.payload.type === "event" && e.payload.event_type === "test") toast("Event tes diterima dari pasangan");
  });
  T.event.listen("inbox-new", (e) => onInboxNew(e.payload));
  loadInbox();
  invoke("get_settings").then((s) => { if (!s.relay_url) go("connection"); }).catch(() => {}); // onboarding: relay first
}
