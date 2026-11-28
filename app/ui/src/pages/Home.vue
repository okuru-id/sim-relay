<script setup>
import { computed, ref, watch } from "vue";
import { IconMoon, IconSun, IconBell, IconChevronRight, IconBattery3, IconAntennaBars5, IconRefresh, IconUsers, IconCircleCheck, IconMessage, IconPlus } from "@tabler/icons-vue";
import { state, go, ago, members, memberName, hasUnread, isDark, toggleTheme } from "../store.js";
import MsgItem from "../components/MsgItem.vue";
import Empty from "../components/Empty.vue";

const s = computed(() => state.status);
const presence = (m) =>
  !s.value.connected ? { cls: "", text: "Belum diketahui" }
  : m.online ? { cls: "on", text: "Online" }
  : { cls: "off", text: `Offline · ${ago(m.seen_at)}` };
// Stacked slider: the active card sits on top, the next ones peek out behind it.
const active = ref(0);
watch(() => members.value.length, (n) => { if (active.value >= n) active.value = Math.max(0, n - 1); });
const slide = (d) => (active.value = Math.min(members.value.length - 1, Math.max(0, active.value + d)));
let x0 = null, swiped = false;
const down = (e) => { x0 = e.clientX; swiped = false; };
const up = (e) => {
  if (x0 === null) return;
  const dx = e.clientX - x0; x0 = null;
  if (Math.abs(dx) > 40) { swiped = true; slide(dx < 0 ? 1 : -1); }
};
const open = () => { if (!swiped) go("pairing"); };
// Touchpad two-finger swipe / horizontal scroll (desktop): one card per gesture.
let wx = 0, wLock = 0;
const wheel = (e) => {
  if (Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return; // vertical: let the page scroll
  e.preventDefault();
  if (Date.now() < wLock) return;
  wx += e.deltaX;
  if (Math.abs(wx) > 40) { slide(wx > 0 ? 1 : -1); wx = 0; wLock = Date.now() + 450; }
};
const depth = (i) => {
  const d = i - active.value;
  return { "--d": Math.max(d, 0), opacity: d < 0 ? 0 : d > 2 ? 0 : 1 - d * 0.3, zIndex: 10 - Math.abs(d),
    transform: d < 0 ? "translateX(-110%) rotate(-4deg)" : `translateX(${Math.min(d, 2) * 12}px) scale(${1 - Math.min(d, 2) * 0.06})`,
    pointerEvents: d === 0 ? "auto" : "none" };
};
// Battery/signal a member last reported (PRD F11/F12); "–" until it does, never made up.
const devOf = (m) => state.statuses[m.device_id] || {};
const battTxt = (m) => (devOf(m).batt == null ? "–" : `${devOf(m).batt}%${devOf(m).charging ? "⚡" : ""}`);
// FR-16: a report older than 30 min (status is re-sent at least every 15) is shown dimmed with its age.
const stale = (m) => !!devOf(m).at && state.now - devOf(m).at > 30 * 60e3;
const NET = { wifi: "Wi-Fi", cell: "Seluler", none: "Offline", other: "Online" };
const netTxt = (m) => { const d = devOf(m); return !d.net ? "–" : d.net === "cell" && d.signal != null ? `${d.signal}/4` : NET[d.net] || "–"; };
const onlineCount = computed(() => members.value.filter((m) => m.online).length);
const heroSub = computed(() =>
  !s.value.joined ? "Belum bergabung ke grup" : !s.value.connected ? (s.value.last_error ? "Relay terputus" : "Menghubungkan…")
  : !members.value.length ? "Belum ada perangkat lain"
  : onlineCount.value ? "Keluarga terhubung" : "Menunggu perangkat lain online");
const today = computed(() => {
  const d = new Date(state.now).toDateString();
  return state.messages.filter((m) => new Date(m.at).toDateString() === d).length;
});
</script>

<template>
  <section>
    <header class="top">
      <div class="brand">
        <span class="logo" aria-hidden="true"><i></i><i></i></span>
        <span><b>SIMRelay</b><small>Family</small></span>
      </div>
      <div class="top-actions">
        <button class="icon-btn" aria-label="Ganti tema" @click="toggleTheme"><component :is="isDark ? IconSun : IconMoon" /></button>
        <button class="icon-btn" aria-label="Notifikasi" @click="go('sms')"><IconBell /><span v-if="hasUnread" class="dot"></span></button>
      </div>
    </header>

    <div class="hero">
      <svg class="hero-bg" viewBox="0 0 400 150" preserveAspectRatio="xMaxYMax slice" aria-hidden="true">
        <path class="hb-cloud" d="M150 150c-4-30 18-54 48-54 6-30 32-52 66-52 24 0 44 12 56 28 7-3 14-4 22-4 26 0 46 18 50 42v40z"/>
        <path class="hb-cloud2" d="M-20 150c0-24 18-42 42-42 8-18 26-28 46-28 26 0 48 18 54 42z"/>
        <path class="hb-link" d="M250 76C280 36 330 36 360 76"/>
        <g transform="translate(222 64) rotate(-8)"><rect width="40" height="64" rx="9" class="hb-teal"/><rect x="5" y="7" width="30" height="48" rx="4" class="hb-mint"/></g>
        <g transform="translate(346 60) rotate(8)"><rect width="40" height="64" rx="9" class="hb-deep"/><rect x="5" y="7" width="30" height="48" rx="4" class="hb-mint"/></g>
        <g class="hb-bubble" transform="translate(287 22)">
          <rect width="34" height="26" rx="8"/><path d="M8 26l-2 8 9-8"/>
          <circle cx="10" cy="13" r="2.5"/><circle cx="17" cy="13" r="2.5"/><circle cx="24" cy="13" r="2.5"/>
        </g>
        <g class="hb-bush"><circle cx="210" cy="144" r="14"/><circle cx="398" cy="140" r="16"/></g>
        <g class="hb-bush2"><circle cx="300" cy="148" r="14"/></g>
      </svg>
      <div>
        <h1>{{ state.myName ? `Halo, ${state.myName} 👋` : "Halo 👋" }}</h1>
        <p>{{ heroSub }}</p>
      </div>
    </div>

    <div v-if="members.length" class="peer-stack" :class="{ multi: members.length > 1 }" @pointerdown="down" @pointerup="up" @pointercancel="x0 = null" @wheel="wheel">
    <button v-for="(m, i) in members" :key="m.device_id" class="peer-card" :style="depth(i)" :tabindex="i === active ? 0 : -1" :aria-hidden="i !== active" @click="open">
      <svg class="peer-hills" viewBox="0 0 240 160" preserveAspectRatio="xMaxYMax slice" aria-hidden="true">
        <path d="M0 160C40 120 70 70 120 64s80 30 120 10v86z" fill="#ffffff" fill-opacity=".05"/>
        <path d="M30 160c30-30 60-62 100-62 36 0 56 26 110 14v48z" fill="#3fb6a8" fill-opacity=".16"/>
        <path d="M90 160c24-22 50-40 84-40 28 0 44 12 66 8v32z" fill="#3fb6a8" fill-opacity=".18"/>
      </svg>
      <span class="peer-top">
        <svg class="peer-phone-art" viewBox="0 0 56 80" aria-hidden="true">
          <defs><linearGradient id="g-screen" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#a8f2e6"/><stop offset="1" stop-color="#22b3a3"/></linearGradient></defs>
          <rect x="4" y="3" width="48" height="74" rx="10" fill="url(#g-screen)" stroke="#f4fffd" stroke-width="4"/>
          <rect x="21" y="8" width="14" height="3" rx="1.5" fill="#12393b" opacity=".5"/>
          <rect x="22" y="68" width="12" height="3" rx="1.5" fill="#12393b" opacity=".4"/>
        </svg>
        <span class="peer-id">
          <b>{{ memberName(m) }}</b>
          <span class="presence" :class="presence(m).cls"><i></i><span>{{ presence(m).text }}</span></span>
        </span>
        <IconChevronRight class="chev" />
      </span>
      <span class="peer-stats">
        <span :class="{ stale: stale(m) }" :title="devOf(m).at ? `Dilaporkan ${ago(devOf(m).at)}` : 'Belum ada laporan'"><IconBattery3 class="batt" /><b>{{ battTxt(m) }}</b></span>
        <span :class="{ stale: stale(m) }" :title="devOf(m).sim === false ? 'SIM target tidak terpasang' : ''"><IconAntennaBars5 /><b>{{ netTxt(m) }}</b></span>
        <span><IconRefresh /><small>{{ stale(m) ? "Status" : "Sinkron" }}<br>{{ stale(m) ? ago(devOf(m).at) : s.connected && m.online ? "aktif" : ago(m.seen_at) }}</small></span>
      </span>
    </button>
    </div>
    <div v-if="members.length > 1" class="peer-dots">
      <button v-for="(m, i) in members" :key="m.device_id" :class="{ on: i === active }" :aria-label="`Tampilkan ${memberName(m)}`" @click="active = i"></button>
    </div>
    <button v-if="!members.length" class="peer-card add-card" @click="go('pairing')">
      <span class="peer-top">
        <span class="peer-phone"><IconPlus /></span>
        <span class="peer-id"><b>Tambah perangkat</b><span class="presence">Undang HP keluarga lewat QR</span></span>
        <IconChevronRight class="chev" />
      </span>
    </button>

    <div class="sec-head"><h2>SMS Terbaru Diterima</h2><button class="link" @click="go('sms')">Lihat semua <IconChevronRight /></button></div>
    <MsgItem v-if="state.messages.length" :m="state.messages[0]" compact />
    <Empty v-else text="Belum ada SMS diterima." />

    <h2 class="sec">Status Keluarga</h2>
    <div class="stats card">
      <div><IconUsers /><b>{{ members.length + 1 }}</b><span>Anggota</span></div>
      <div><IconCircleCheck class="ok" /><b>{{ (s.connected ? 1 : 0) + onlineCount }}</b><span>Online</span></div>
      <div><IconMessage /><b>{{ today }}</b><span>SMS hari ini</span></div>
    </div>
  </section>
</template>
