<script setup>
import { ref, onMounted, onUnmounted, defineAsyncComponent } from "vue";
import { IconHome, IconMessage, IconMapPin, IconUser, IconRefresh, IconMinus, IconX, IconWifi, IconWifiOff, IconSun, IconMoon, IconBell } from "@tabler/icons-vue";
import { state, go, cancelScan, refresh, toast, hhmm, isDark, toggleTheme, hasUnread } from "./store.js";
import Home from "./pages/Home.vue";
import Sms from "./pages/Sms.vue";
const Location = defineAsyncComponent(() => import("./pages/Location.vue")); // map libs load only when opened
import Profile from "./pages/Profile.vue";
import Connection from "./pages/Connection.vue";
import Pairing from "./pages/Pairing.vue";

const pages = { home: Home, sms: Sms, location: Location, profile: Profile, connection: Connection, pairing: Pairing };
const tabs = [
  { id: "home", label: "Beranda", icon: IconHome },
  { id: "sms", label: "SMS", icon: IconMessage },
  { id: "location", label: "Lokasi", icon: IconMapPin },
  { id: "profile", label: "Profil", icon: IconUser },
];
const tabOf = { connection: "profile", pairing: "profile" };

// Desktop: frameless window, so we draw a phone-style status bar with window controls.
const desktop = document.documentElement.classList.contains("desktop");
const win = () => window.__TAURI__?.window.getCurrentWindow();

// Pull down at the top to refresh, only on pages that show live data.
const REFRESHABLE = ["home", "sms", "pairing"];
const PULL_AT = 70;
const pull = ref(0);
const busy = ref(false);
let y0 = null;
const blocked = () => busy.value || !REFRESHABLE.includes(state.page) || state.dialog || state.openMsg || state.scanning;
const onStart = (e) => { y0 = !blocked() && window.scrollY <= 0 ? e.touches[0].clientY : null; };
const onMove = (e) => {
  if (y0 === null) return;
  const dy = e.touches[0].clientY - y0;
  pull.value = dy > 0 && window.scrollY <= 0 ? Math.min(dy * 0.5, 100) : 0;
};
async function onEnd() {
  if (y0 === null) return;
  y0 = null;
  if (pull.value < PULL_AT) { pull.value = 0; return; }
  busy.value = true;
  pull.value = PULL_AT;
  const spin = new Promise((r) => setTimeout(r, 700)); // keep the spinner visible even if refresh is instant
  try { await refresh(); } catch (e) { toast(String(e)); }
  await spin;
  busy.value = false;
  pull.value = 0;
}
async function copyMsg(m) {
  try { await navigator.clipboard.writeText(m.body); toast("Isi SMS disalin"); } catch { toast("Gagal menyalin"); }
}

const opts = { passive: true };
onMounted(() => { addEventListener("touchstart", onStart, opts); addEventListener("touchmove", onMove, opts); addEventListener("touchend", onEnd); addEventListener("touchcancel", onEnd); });
onUnmounted(() => { removeEventListener("touchstart", onStart); removeEventListener("touchmove", onMove); removeEventListener("touchend", onEnd); removeEventListener("touchcancel", onEnd); });
</script>

<template>
  <div class="ptr" :class="{ ready: pull >= PULL_AT, busy }" :style="{ transform: `translate(-50%, ${pull - 48}px)`, opacity: pull ? 1 : 0 }" aria-hidden="true">
    <IconRefresh :style="{ transform: busy ? '' : `rotate(${pull * 3.6}deg)` }" />
  </div>
  <header v-if="desktop" class="titlebar" data-tauri-drag-region>
    <span class="tb-left" data-tauri-drag-region><time data-tauri-drag-region>{{ hhmm(state.now) }}</time>
      <component :is="state.online ? IconWifi : IconWifiOff" class="sig" :class="{ off: !state.online }" :aria-label="state.online ? 'Wi-Fi tersambung' : 'Offline'" data-tauri-drag-region /></span>
    <span class="island" aria-hidden="true"></span>
    <span class="win-btns">
      <button aria-label="Ganti tema" @click="toggleTheme"><component :is="isDark ? IconSun : IconMoon" /></button>
      <button aria-label="Notifikasi" class="bell" @click="go('sms')"><IconBell /><i v-if="hasUnread"></i></button>
      <button aria-label="Minimalkan" @click="win()?.minimize()"><IconMinus /></button>
      <button aria-label="Tutup" class="close" @click="win()?.close()"><IconX /></button>
    </span>
  </header>
  <main>
    <component :is="pages[state.page]" class="page" />
  </main>
  <nav class="tabs">
    <button v-for="t in tabs" :key="t.id" :class="{ active: (tabOf[state.page] || state.page) === t.id }" @click="go(t.id)">
      <component :is="t.icon" /><span>{{ t.label }}</span>
    </button>
  </nav>
  <div v-if="state.scanning" class="scanner">
    <p>Arahkan kamera ke kode QR</p>
    <div class="finder"></div>
    <button class="btn" @click="cancelScan">Batal</button>
  </div>
  <div v-if="state.openMsg" class="sheet-bg" @click.self="state.openMsg = null">
    <div class="sheet msg-detail" role="dialog" aria-modal="true" :aria-label="`SMS dari ${state.openMsg.sender}`">
      <b>{{ state.openMsg.sender }}</b>
      <small class="sim">{{ new Date(state.openMsg.at).toLocaleDateString("id-ID", { day: "numeric", month: "short" }) }} · {{ hhmm(state.openMsg.at) }}<template v-if="state.openMsg.sim"> · {{ state.openMsg.sim }}</template></small>
      <p class="msg-body">{{ state.openMsg.body }}</p>
      <div class="sheet-actions">
        <button v-if="state.openMsg.kind === 'sos'" class="btn ghost" @click="state.openMsg = null; go('location')">Lihat di peta</button>
        <button v-else class="btn ghost" @click="copyMsg(state.openMsg)">Salin</button>
        <button class="btn" @click="state.openMsg = null">Tutup</button>
      </div>
    </div>
  </div>
  <div v-if="state.dialog" class="sheet-bg" @click.self="state.dialog.done(false)">
    <div class="sheet" role="alertdialog" aria-modal="true" :aria-label="state.dialog.title">
      <b>{{ state.dialog.title }}</b>
      <p>{{ state.dialog.text }}</p>
      <div class="sheet-actions">
        <button class="btn ghost" @click="state.dialog.done(false)">Batal</button>
        <button class="btn danger-fill" @click="state.dialog.done(true)">{{ state.dialog.ok }}</button>
      </div>
    </div>
  </div>
  <div v-if="state.toast" class="toast" role="status">{{ state.toast }}</div>
</template>
