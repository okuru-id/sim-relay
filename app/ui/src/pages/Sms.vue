<script setup>
import { ref, computed } from "vue";
import { IconDotsVertical, IconSearch } from "@tabler/icons-vue";
import { state, toast } from "../store.js";
import MsgItem from "../components/MsgItem.vue";
import Empty from "../components/Empty.vue";

const q = ref("");
const filter = ref("all");
const filters = [{ id: "all", label: "Semua" }, { id: "otp", label: "OTP" }, { id: "info", label: "Info" }];
const list = computed(() => {
  const s = q.value.trim().toLowerCase();
  return state.messages.filter((m) => (filter.value === "all" || m.kind === filter.value) && (!s || (m.sender + " " + m.body).toLowerCase().includes(s)));
});
</script>

<template>
  <section>
    <header class="title-row">
      <div><h1>Pesan SMS</h1><p class="sub">Kelola SMS keluarga dalam satu tempat</p></div>
      <button class="icon-btn" aria-label="Opsi" @click="toast('Belum ada opsi')"><IconDotsVertical /></button>
    </header>
    <label class="search"><IconSearch /><input v-model="q" type="search" placeholder="Cari pengirim atau isi pesan…"></label>
    <div class="chips" role="tablist">
      <button v-for="f in filters" :key="f.id" class="chip" :class="{ active: filter === f.id }" @click="filter = f.id">{{ f.label }}</button>
    </div>
    <div class="sms-list">
      <MsgItem v-for="m in list" :key="m.id" :m="m" />
      <Empty v-if="!list.length" :text="state.messages.length ? 'Tidak ada pesan yang cocok.' : 'Belum ada SMS dari SIM target.'" />
    </div>
  </section>
</template>
