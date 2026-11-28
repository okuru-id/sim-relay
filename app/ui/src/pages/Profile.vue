<script setup>
import { computed } from "vue";
import { IconUrgent, IconChevronRight, IconBattery3, IconAntennaBars5, IconMapPin, IconLink, IconShieldCheck } from "@tabler/icons-vue";
import { state, go, hhmm, toast } from "../store.js";

const s = computed(() => state.status);
const batt = computed(() => state.myBatt);
const battCls = computed(() => (batt.value == null ? "muted" : batt.value <= 10 ? "bad" : batt.value <= 20 ? "warn" : ""));
const relaySub = computed(() =>
  (s.value.connected ? `Sejak ${s.value.last_connected ? hhmm(s.value.last_connected) : "–"}` : s.value.last_error || "Belum diatur") +
  (s.value.outbox ? ` · ${s.value.outbox} SMS menunggu pasangan online` : ""));
const ok = computed(() => state.online && s.value.connected && (batt.value == null || batt.value > 20));
const safeSub = computed(() =>
  ok.value
    ? "Relay terhubung, internet tersedia" + (batt.value == null ? "." : ", dan baterai cukup.")
    : [!state.online && "Tidak ada internet", !s.value.connected && "relay terputus", batt.value != null && batt.value <= 20 && "baterai rendah"].filter(Boolean).join(", ") + ".");
</script>

<template>
  <section>
    <header><h1>Keamanan Keluarga</h1><p class="sub">Fitur keselamatan &amp; kondisi perangkat</p></header>
    <button class="sos" @click="toast('SOS belum tersedia di versi ini')">
      <IconUrgent class="siren" />
      <span class="sos-txt"><b>SOS</b><span>Kirim sinyal darurat<br>ke keluarga sekarang</span></span>
      <IconChevronRight class="chev" />
    </button>

    <h2 class="sec">Status Keselamatan</h2>
    <div class="rows">
      <div class="row-card"><span class="ri batt-ic"><IconBattery3 /></span><span class="rt"><b>Baterai</b><small>Kondisi perangkat ini</small></span><span class="pill" :class="battCls">{{ batt == null ? "Tidak diketahui" : `${batt}%` }}</span></div>
      <div class="row-card"><span class="ri"><IconAntennaBars5 /></span><span class="rt"><b>Jaringan</b><small>{{ state.online ? (state.netType ? `Koneksi ${state.netType.toUpperCase()}` : "Terhubung ke internet") : "Tidak ada internet" }}</small></span><span class="pill" :class="{ bad: !state.online }">{{ state.online ? "Stabil" : "Offline" }}</span></div>
      <div class="row-card"><span class="ri"><IconMapPin /></span><span class="rt"><b>Berbagi Lokasi</b><small>Lokasi perangkat ini dapat dilihat pasangan</small></span><span class="pill muted">Nonaktif</span></div>
      <div class="row-card"><span class="ri"><IconLink /></span><span class="rt"><b>Relay</b><small>{{ relaySub }}</small></span><span class="pill" :class="{ bad: !s.connected }">{{ s.connected ? "Terhubung" : "Terputus" }}</span></div>
    </div>

    <div class="safe card">
      <span class="ri big"><IconShieldCheck /></span>
      <span class="rt"><b>{{ ok ? "Perangkat dalam kondisi aman" : "Perlu perhatian" }}</b><small>{{ safeSub }}</small></span>
    </div>

    <h2 class="sec">Pengaturan</h2>
    <div class="rows">
      <button class="row-card" @click="go('connection')"><span class="ri"><IconLink /></span><span class="rt"><b>Pengaturan Koneksi</b><small>URL relay, Device ID, kunci perangkat</small></span><IconChevronRight class="chev" /></button>
    </div>
  </section>
</template>
