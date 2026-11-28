<script setup>
import { ref, computed } from "vue";
import { IconSearch, IconSend } from "@tabler/icons-vue";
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
    <label class="search"><IconSearch /><input v-model="q" type="search" placeholder="Cari pengirim atau isi pesan…"></label>
    <div class="chips" role="tablist">
      <button v-for="f in filters" :key="f.id" class="chip" :class="{ active: filter === f.id }" @click="filter = f.id">{{ f.label }}</button>
    </div>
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
