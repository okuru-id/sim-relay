<script setup>
import { computed, ref, onUnmounted } from "vue";
import { IconUrgent, IconChevronRight, IconBattery3, IconAntennaBars5, IconMapPin, IconLink, IconShieldCheck, IconQrcode, IconPhoneCall, IconDeviceSim, IconPlayerPause, IconBolt, IconPower } from "@tabler/icons-vue";
import { state, go, hhmm, toast, members, ask, invoke } from "../store.js";

const s = computed(() => state.status);
const desktop = document.documentElement.classList.contains("desktop"); // no GPS on desktop

// PRD F10: explicit action with a 5 s countdown that can be cancelled.
const count = ref(0);
let timer;
const where = computed(() => (state.shareLocation ? "beserta lokasi terakhir HP ini" : "tanpa lokasi (Berbagi Lokasi belum aktif)"));
function sos() {
  count.value = 5;
  timer = setInterval(() => { if (--count.value <= 0) { clearInterval(timer); sendSos(); } }, 1000);
}
function cancelSos() { clearInterval(timer); count.value = 0; }
onUnmounted(() => clearInterval(timer));
const dial = () => invoke("dial_emergency").catch((e) => toast(String(e)));
async function sendSos() {
  try {
    const n = await invoke("send_sos");
    toast(s.value.connected ? `SOS dikirim ke ${n} perangkat` : `SOS diantrekan untuk ${n} perangkat, terkirim saat tersambung`);
  } catch (e) { toast(String(e)); }
}
const mine = computed(() => state.statuses[state.myId] || {});
const netSub = computed(() => {
  const m = mine.value;
  if (m.net === "wifi") return `Wi-Fi${m.signal != null ? ` · sinyal ${m.signal}/4` : ""}`;
  if (m.net === "cell") return `Seluler${m.signal != null ? ` · sinyal ${m.signal}/4` : ""}`;
  if (m.net === "other") return "Kabel / lainnya";
  return state.online ? (state.netType ? `Koneksi ${state.netType.toUpperCase()}` : "Terhubung ke internet") : "Tidak ada internet";
});
const batt = computed(() => mine.value.batt ?? state.myBatt);
// Target SIM: true present, false chosen but gone (forwarding stopped), null none chosen.
const sim = computed(() => mine.value.sim);
async function toggle(cmd, key, on, msg) {
  try { await invoke(cmd, { on }); state[key] = on; toast(msg); } catch (e) { toast(String(e)); }
}
const GUIDE = {
  xiaomi: "Keamanan → Izin → Mulai otomatis: aktifkan SIMRelay. Lalu Setelan aplikasi → SIMRelay → Penghemat baterai: Tanpa batasan.",
  oppo: "Setelan → Baterai → Pengoptimalan → SIMRelay: Jangan optimalkan, dan izinkan Mulai otomatis di Manajemen aplikasi.",
  realme: "Setelan → Baterai → SIMRelay: izinkan aktivitas latar belakang dan Mulai otomatis.",
  vivo: "i Manager → Manajemen aplikasi → Mulai otomatis: aktifkan SIMRelay; Baterai → Konsumsi daya latar tinggi: izinkan.",
  samsung: "Setelan → Baterai → Batas penggunaan latar: keluarkan SIMRelay dari Aplikasi tidur, lalu tambahkan ke Aplikasi tidak pernah tidur.",
};
// Desktop: run at login, hidden in the tray.
const autostart = ref(false);
if (desktop) invoke("get_autostart").then((v) => (autostart.value = v)).catch(() => {});
async function toggleAutostart() {
  const on = !autostart.value;
  try { await invoke("set_autostart", { on }); autostart.value = on; toast(on ? "SIMRelay berjalan otomatis saat login" : "Tidak berjalan otomatis lagi"); } catch (e) { toast(String(e)); }
}
async function bgHelp() {
  if (!mine.value.bg_ok) await invoke("request_bg_exempt").catch(() => {});
  const g = GUIDE[mine.value.maker] || "Jika HP punya pengaturan Mulai otomatis atau penghemat baterai per aplikasi, izinkan SIMRelay berjalan di latar.";
  await ask("Agar SIMRelay tetap berjalan", g, "Mengerti");
}
const battCls = computed(() => (batt.value == null ? "muted" : batt.value <= 10 ? "bad" : batt.value <= 20 ? "warn" : ""));
const relaySub = computed(() =>
  (s.value.connected ? `Sejak ${s.value.last_connected ? hhmm(s.value.last_connected) : "–"}` : s.value.last_error || "Belum diatur") +
  (s.value.outbox ? ` · ${s.value.outbox} SMS menunggu pasangan online` : ""));
const ok = computed(() => state.online && s.value.connected && (batt.value == null || batt.value > 20) && sim.value !== false);
const safeSub = computed(() =>
  ok.value
    ? "Relay terhubung, internet tersedia" + (batt.value == null ? "." : ", dan baterai cukup.")
    : [!state.online && "Tidak ada internet", !s.value.connected && "relay terputus", batt.value != null && batt.value <= 20 && "baterai rendah", sim.value === false && "SIM target tidak terpasang"].filter(Boolean).join(", ") + ".");
</script>

<template>
  <section>
    <header><h1>Keamanan Keluarga</h1><p class="sub">Fitur keselamatan &amp; kondisi perangkat</p></header>
    <button class="sos" @click="sos">
      <IconUrgent class="siren" />
      <span class="sos-txt"><b>SOS</b><span>Kirim sinyal darurat<br>ke keluarga sekarang</span></span>
      <IconChevronRight class="chev" />
    </button>
    <button v-if="!desktop" class="btn ghost danger" @click="dial"><IconPhoneCall /> Panggil layanan darurat (112)</button>

    <h2 class="sec">Status Keselamatan</h2>
    <div class="rows">
      <div class="row-card"><span class="ri batt-ic"><IconBattery3 /></span><span class="rt"><b>Baterai</b><small>Kondisi perangkat ini</small></span><span class="pill" :class="battCls">{{ batt == null ? "Tidak diketahui" : `${batt}%` }}</span></div>
      <div class="row-card"><span class="ri"><IconAntennaBars5 /></span><span class="rt"><b>Jaringan</b><small>{{ netSub }}</small></span><span class="pill" :class="{ bad: !state.online }">{{ state.online ? "Stabil" : "Offline" }}</span></div>
      <button v-if="!desktop" class="row-card" @click="go('location')"><span class="ri"><IconMapPin /></span><span class="rt"><b>Berbagi Lokasi</b><small>{{ state.shareLocation ? "Lokasi HP ini terlihat oleh keluarga" : "Aktifkan di menu Lokasi" }}</small></span><span class="pill" :class="{ muted: !state.shareLocation }">{{ state.shareLocation ? "Aktif" : "Nonaktif" }}</span></button>
      <div v-if="!desktop && sim != null" class="row-card"><span class="ri"><IconDeviceSim /></span><span class="rt"><b>SIM target</b><small>{{ sim ? "Terpasang, SMS diteruskan" : "Tidak ditemukan: penerusan berhenti sampai SIM dipilih ulang" }}</small></span><span class="pill" :class="{ bad: !sim }">{{ sim ? "OK" : "Hilang" }}</span></div>
      <div class="row-card"><span class="ri"><IconLink /></span><span class="rt"><b>Relay</b><small>{{ relaySub }}</small></span><span class="pill" :class="{ bad: !s.connected }">{{ s.connected ? "Terhubung" : "Terputus" }}</span></div>
    </div>

    <div class="safe card">
      <span class="ri big"><IconShieldCheck /></span>
      <span class="rt"><b>{{ ok ? "Perangkat dalam kondisi aman" : "Perlu perhatian" }}</b><small>{{ safeSub }}</small></span>
    </div>

    <h2 class="sec">Privasi &amp; Berbagi</h2>
    <div class="rows">
      <button class="row-card" @click="toggle('set_share_status', 'shareStatus', !state.shareStatus, state.shareStatus ? 'Baterai & sinyal tidak dibagikan lagi' : 'Baterai & sinyal dibagikan ke keluarga')"><span class="ri"><IconBattery3 /></span><span class="rt"><b>Bagikan baterai &amp; sinyal</b><small>Termasuk peringatan baterai 20% dan 10%</small></span><span class="pill" :class="{ muted: !state.shareStatus }">{{ state.shareStatus ? "Aktif" : "Nonaktif" }}</span></button>
      <button class="row-card" @click="toggle('set_paused', 'paused', !state.paused, state.paused ? 'Berbagi dilanjutkan' : 'Semua berbagi dijeda (SOS tetap bisa)')"><span class="ri"><IconPlayerPause /></span><span class="rt"><b>Jeda semua berbagi</b><small>SMS, lokasi, dan status berhenti dikirim. SOS tetap bisa.</small></span><span class="pill" :class="{ warn: state.paused, muted: !state.paused }">{{ state.paused ? "Dijeda" : "Tidak" }}</span></button>
      <button v-if="desktop" class="row-card" @click="toggleAutostart"><span class="ri"><IconPower /></span><span class="rt"><b>Jalankan saat login</b><small>Mulai tersembunyi di tray, relay tetap aktif</small></span><span class="pill" :class="{ muted: !autostart }">{{ autostart ? "Aktif" : "Nonaktif" }}</span></button>
      <button v-if="!desktop" class="row-card" @click="bgHelp"><span class="ri"><IconBolt /></span><span class="rt"><b>Tetap berjalan di latar</b><small>Pengecualian penghemat baterai &amp; Mulai otomatis</small></span><span class="pill" :class="{ warn: mine.bg_ok === false, muted: mine.bg_ok == null }">{{ mine.bg_ok ? "Aktif" : mine.bg_ok === false ? "Perlu izin" : "–" }}</span></button>
    </div>

    <h2 class="sec">Pengaturan</h2>
    <div class="rows">
      <button class="row-card" @click="go('pairing')"><span class="ri"><IconQrcode /></span><span class="rt"><b>Perangkat Keluarga</b><small>{{ members.length ? `${members.length} perangkat lain di grup` : state.status.joined ? "Belum ada perangkat lain · undang lewat QR" : "Belum bergabung · pindai QR" }}</small></span><IconChevronRight class="chev" /></button>
      <button class="row-card" @click="go('connection')"><span class="ri"><IconLink /></span><span class="rt"><b>Pengaturan Koneksi</b><small>URL relay, nama, SIM yang diteruskan</small></span><IconChevronRight class="chev" /></button>
    </div>
    <div v-if="count" class="sheet-bg">
      <div class="sheet sos-count" role="alertdialog" aria-modal="true" aria-label="SOS akan dikirim">
        <b>SOS dikirim dalam {{ count }}…</b>
        <p>Semua anggota keluarga menerima sinyal darurat {{ where }}.</p>
        <div class="sheet-actions">
          <button class="btn ghost" @click="cancelSos">Batal</button>
          <button class="btn danger-fill" @click="cancelSos(); sendSos()">Kirim sekarang</button>
        </div>
      </div>
    </div>
  </section>
</template>
