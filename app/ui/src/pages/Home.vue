<script setup>
import { computed } from "vue";
import { IconMoon, IconSun, IconBell, IconChevronRight, IconBattery3, IconAntennaBars5, IconRefresh, IconUsers, IconCircleCheck, IconMessage } from "@tabler/icons-vue";
import { state, go, ago, peerLabel, hasUnread, isDark, toggleTheme } from "../store.js";
import MsgItem from "../components/MsgItem.vue";
import Empty from "../components/Empty.vue";

const s = computed(() => state.status);
const presence = computed(() =>
  s.value.peer_online === true ? { cls: "on", text: "Online" }
  : s.value.peer_online === false ? { cls: "off", text: `Offline · ${ago(s.value.peer_since)}` }
  : { cls: "", text: "Belum diketahui" });
const heroSub = computed(() =>
  s.value.connected ? (s.value.peer_online ? "Keluarga terhubung" : "Menunggu pasangan online")
  : s.value.last_error ? "Relay terputus" : "Menghubungkan…");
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

    <button class="peer-card" @click="go('profile')">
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
          <b>{{ peerLabel }}</b>
          <span class="presence" :class="presence.cls"><i></i><span>{{ presence.text }}</span></span>
        </span>
        <IconChevronRight class="chev" />
      </span>
      <span class="peer-stats">
        <span><IconBattery3 class="batt" /><b>–</b></span>
        <span><IconAntennaBars5 /><b>–</b></span>
        <span><IconRefresh /><small>Sinkron<br>{{ s.connected ? "aktif" : ago(s.last_connected) }}</small></span>
      </span>
    </button>

    <div class="sec-head"><h2>SMS Terbaru Diterima</h2><button class="link" @click="go('sms')">Lihat semua <IconChevronRight /></button></div>
    <MsgItem v-if="state.messages.length" :m="state.messages[0]" compact />
    <Empty v-else text="Belum ada SMS diterima." />

    <h2 class="sec">Status Keluarga</h2>
    <div class="stats card">
      <div><IconUsers /><b>2</b><span>Anggota</span></div>
      <div><IconCircleCheck class="ok" /><b>{{ (s.connected ? 1 : 0) + (s.peer_online ? 1 : 0) }}</b><span>Online</span></div>
      <div><IconMessage /><b>{{ today }}</b><span>SMS hari ini</span></div>
    </div>
  </section>
</template>
