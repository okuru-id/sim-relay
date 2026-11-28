<script setup>
import { ref, computed, onMounted, onUnmounted } from "vue";
import { IconSearch, IconSend, IconFilter, IconCheck } from "@tabler/icons-vue";
import { state, hhmm, isAlert } from "../store.js";
import MsgItem from "../components/MsgItem.vue";
import Empty from "../components/Empty.vue";

const q = ref("");
const filter = ref("all");
// "Peringatan" = activity (SOS, battery, member offline, places); "Diteruskan" = SMS this phone sent on.
const filters = computed(() => [
  { id: "all", label: "Semua" }, { id: "otp", label: "OTP" }, { id: "info", label: "Info" }, { id: "alert", label: "Peringatan" },
  ...(state.sent.length ? [{ id: "sent", label: "Diteruskan" }] : []),
]);
const menu = ref(false);
const pick = (id) => { filter.value = id; menu.value = false; };
const cur = computed(() => filters.value.find((f) => f.id === filter.value));
const closeOutside = (e) => { if (!e.target.closest(".filter")) menu.value = false; };
onMounted(() => addEventListener("pointerdown", closeOutside));
onUnmounted(() => removeEventListener("pointerdown", closeOutside));
const match = (m) => filter.value === "all" || (filter.value === "alert" ? isAlert(m) : m.kind === filter.value);
const has = (t) => { const s = q.value.trim().toLowerCase(); return !s || t.toLowerCase().includes(s); };
const list = computed(() => state.messages.filter((m) => match(m) && has(m.sender + " " + m.body)));
const sent = computed(() => state.sent.filter((m) => has(m.sender + " " + m.body)));
const BADGE = { pending: ["Tertunda", "warn"], delivered: ["Terkirim", ""], expired: ["Kedaluwarsa", "bad"] };
</script>

<template>
  <section>
    <header class="title-row">
      <div><h1>Pesan &amp; Aktivitas</h1><p class="sub">SMS dari SIM target dan peringatan keluarga</p></div>
    </header>
    <div class="search-row">
      <label class="search"><IconSearch /><input v-model="q" type="search" placeholder="Cari pengirim atau isi…"></label>
      <div class="filter">
        <button class="filter-btn" :class="{ on: filter !== 'all' }" :aria-label="`Filter: ${cur?.label}`" aria-haspopup="menu" :aria-expanded="menu" @click="menu = !menu"><IconFilter /><i v-if="filter !== 'all'"></i></button>
        <div v-if="menu" class="filter-menu" role="menu">
          <button v-for="f in filters" :key="f.id" role="menuitemradio" :aria-checked="filter === f.id" :class="{ active: filter === f.id }" @click="pick(f.id)">{{ f.label }}<IconCheck v-if="filter === f.id" /></button>
        </div>
      </div>
    </div>
    <p v-if="filter !== 'all'" class="filter-tag">Menampilkan: <b>{{ cur?.label }}</b> <button @click="filter = 'all'">Hapus filter</button></p>
    <div v-if="filter === 'sent'" class="sms-list">
      <div v-for="m in sent" :key="m.event_id" class="msg">
        <span class="av"><IconSend /></span>
        <span class="mt">
          <span class="mh"><b>{{ m.sender }}</b><time>{{ hhmm(m.at) }}</time></span>
          <span class="mb"><p>{{ m.body }}</p><span class="pill sm" :class="BADGE[m.status]?.[1]">{{ BADGE[m.status]?.[0] || m.status }}</span></span>
        </span>
      </div>
      <Empty v-if="!sent.length" text="Tidak ada SMS diteruskan yang cocok." />
    </div>
    <div v-else class="sms-list">
      <MsgItem v-for="m in list" :key="m.id" :m="m" />
      <Empty v-if="!list.length" :text="state.messages.length ? 'Tidak ada pesan yang cocok.' : 'Belum ada SMS atau peringatan.'" />
    </div>
  </section>
</template>
