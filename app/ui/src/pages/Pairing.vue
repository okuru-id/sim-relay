<script setup>
import { ref, computed, onMounted, onUnmounted, watch } from "vue";
import QRCode from "qrcode";
import { IconChevronLeft, IconDeviceMobile, IconQrcode, IconScan, IconClipboardText, IconTrash, IconCrown, IconUserCircle } from "@tabler/icons-vue";
import { state, go, invoke, toast, scanQr, applyQr, ask, members, memberName, ago } from "../store.js";

const qrSvg = ref("");
const expiresAt = ref(0);
const pasted = ref("");
const busy = ref(false);
const left = computed(() => Math.max(0, Math.ceil((expiresAt.value - state.now) / 60000)));
const joined = computed(() => !!state.status.joined);
let tick;

async function showInvite() {
  busy.value = true;
  try {
    const text = await invoke("invite");
    qrSvg.value = await QRCode.toString(text, { type: "svg", margin: 1, errorCorrectionLevel: "M" });
    state.now = Date.now();
    expiresAt.value = state.now + 10 * 60000;
  } catch (e) { toast(String(e)); }
  busy.value = false;
}
async function apply(text) {
  if (!text) return;
  try { await applyQr(text); pasted.value = ""; } catch (e) { toast(String(e)); }
}
async function scan() {
  try { await apply(await scanQr()); } catch (e) { if (String(e) !== "cancelled") toast(String(e)); }
}
async function remove(m) {
  const text = m.main
    ? "Ini perangkat utama yang sedang offline (mis. HP hilang atau instalasi lama). Perangkat tertua berikutnya jadi utama."
    : "Perangkat itu harus memindai QR lagi untuk bergabung.";
  if (!(await ask(`Keluarkan ${memberName(m)}?`, text, "Keluarkan"))) return;
  try { await invoke("remove_member", { deviceId: m.device_id }); toast(`${memberName(m)} dikeluarkan`); } catch (e) { toast(String(e)); }
}
async function leave() {
  if (!(await ask("Keluar dari grup?", "HP ini berhenti mengirim dan menerima SMS sampai bergabung lagi.", "Keluar"))) return;
  try {
    const s = await invoke("get_settings");
    await invoke("remove_member", { deviceId: s.device_id });
    toast("Keluar dari grup");
  } catch (e) { toast(String(e)); }
}

// The invite is single-use: hide it once someone new joins, or when it expires.
watch(() => members.value.length, (n, o) => { if (n > o) qrSvg.value = ""; });
watch(left, (m) => { if (m === 0) qrSvg.value = ""; });
onMounted(() => { tick = setInterval(() => (state.now = Date.now()), 15000); });
onUnmounted(() => clearInterval(tick));
</script>

<template>
  <section class="sub-page">
    <header class="back-row"><button class="icon-btn" aria-label="Kembali" @click="go('profile')"><IconChevronLeft /></button><h1>Perangkat Keluarga</h1></header>

    <div class="card form stack">
      <div v-if="joined" class="peer-row">
        <span class="peer-phone sm"><IconDeviceMobile /></span>
        <span class="rt"><b>{{ state.myName || "HP ini" }}</b><small>{{ state.status.is_main ? "Utama · " : "" }}{{ state.status.connected ? "tersambung ke relay" : "menghubungkan…" }}</small><small v-if="state.status.fingerprint" class="fp">Kunci {{ state.status.fingerprint }}</small></span>
        <span class="pill" :class="{ muted: !state.status.connected }">{{ state.status.connected ? "Online" : "Offline" }}</span>
        <span class="icon-btn me-mark" title="HP ini" aria-label="HP ini"><IconUserCircle /></span>
      </div>
      <p v-if="!joined" class="hint" style="margin:0">HP ini belum bergabung. Pindai QR di halaman Worker, atau QR undangan dari HP keluarga yang sudah bergabung.</p>
      <p v-else-if="!members.length" class="hint" style="margin:0">Belum ada perangkat lain. Undang HP keluarga dengan QR di bawah.</p>
      <p v-else class="hint" style="margin:0">Pesan dienkripsi ujung-ke-ujung. Cocokkan kode <b>Kunci</b> tiap perangkat dengan yang tampil di HP-nya sendiri.</p>
      <div v-for="m in members" :key="m.device_id" class="peer-row">
        <span class="peer-phone sm"><IconDeviceMobile /></span>
        <span class="rt"><b>{{ memberName(m) }}</b><small>{{ m.main ? "Utama · " : "" }}{{ m.device_id }} · {{ m.online ? "online" : `terakhir ${ago(m.seen_at)}` }}</small><small v-if="m.key_changed" class="fp bad">Kunci berubah: pesan dihentikan. Keluarkan lalu undang ulang.</small><small v-else-if="m.fingerprint" class="fp">Kunci {{ m.fingerprint }}</small></span>
        <span class="pill" :class="{ muted: !m.online }">{{ m.online ? "Online" : "Offline" }}</span>
        <button v-if="!m.main || !m.online" class="icon-btn" :aria-label="`Keluarkan ${memberName(m)}`" @click="remove(m)"><IconTrash /></button>
        <span v-else class="icon-btn" title="Perangkat utama tidak bisa dikeluarkan"><IconCrown /></span>
      </div>
    </div>

    <template v-if="joined">
      <h2 class="sec">Undang perangkat</h2>
      <div class="card form">
        <template v-if="qrSvg">
          <div class="qr-box" v-html="qrSvg"></div>
          <p class="hint">Pindai dari HP baru: <b>Profil → Perangkat Keluarga → Pindai QR</b>. Berlaku {{ left }} menit, sekali pakai.</p>
        </template>
        <p v-else class="hint">QR berisi alamat relay dan kode undangan sekali pakai. Bisa diulang untuk tiap HP.</p>
        <button class="btn" :disabled="busy || !state.status.connected" @click="showInvite"><IconQrcode /> {{ qrSvg ? "Buat QR baru" : "Tampilkan QR undangan" }}</button>
        <p v-if="!state.status.connected" class="result bad">Perlu terhubung ke relay untuk membuat undangan.</p>
      </div>
    </template>

    <h2 class="sec">{{ joined ? "Pindah / gabung ulang" : "Gabung ke grup" }}</h2>
    <div class="card form stack">
      <button class="btn" :class="{ ghost: joined }" @click="scan"><IconScan /> Pindai QR</button>
      <p class="hint" style="margin:0">QR undangan dari HP anggota, atau QR di halaman Worker (URL relay ikut terisi otomatis).</p>
      <label>Atau tempel isi kode<textarea v-model="pasted" rows="3" placeholder='{"t":"simrelay-join",…} atau kunci 32 karakter'></textarea></label>
      <button class="btn ghost" :disabled="!pasted.trim()" @click="apply(pasted)"><IconClipboardText /> Terapkan</button>
    </div>

    <button v-if="joined" class="btn ghost danger" @click="leave">Keluar dari grup</button>
  </section>
</template>
