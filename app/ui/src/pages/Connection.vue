<script setup>
import { ref, reactive, computed, onMounted } from "vue";
import { IconChevronLeft, IconScan, IconPlugConnectedX, IconKey } from "@tabler/icons-vue";
import { state, go, invoke, toast, loadInbox, scanQr, applyQr, ask } from "../store.js";

const form = reactive({ name: "", url: "", id: "" });
const result = reactive({ ok: true, text: "" });
const testing = ref(false);
const joinKey = ref("");
const sims = ref({ permission: true, sims: [], targets: [] });

async function loadSettings() {
  try {
    const s = await invoke("get_settings");
    form.url = s.relay_url;
    form.id = s.device_id;
    form.name = s.name;
  } catch {}
}
async function loadSims() {
  try { sims.value = await invoke("list_sims"); } catch {}
}
onMounted(() => { loadSettings(); loadSims(); });

const link = computed(() => {
  const st = state.status;
  return !st.joined ? { cls: "off", text: "Belum bergabung · pindai QR untuk menyambung" }
    : st.connected ? { cls: "on", text: "Terhubung ke relay" }
    : { cls: "", text: st.last_error || "Menghubungkan…" };
});
// Disconnecting forgets this phone's token: reconnecting needs a fresh QR scan.
async function disconnect() {
  if (!(await ask("Putuskan koneksi?", "HP ini keluar dari grup. Untuk menyambung lagi, pindai ulang QR di halaman Worker atau QR undangan.", "Putuskan"))) return;
  try {
    const s = await invoke("get_settings");
    await invoke("remove_member", { deviceId: s.device_id });
    show(true, "Koneksi diputus. Pindai QR untuk menyambung lagi.");
  } catch (e) { show(false, String(e)); }
}

const show = (ok, text) => Object.assign(result, { ok, text });
async function save() {
  await invoke("save_settings", { relayUrl: form.url, deviceId: form.id, name: form.name });
  state.myName = form.name.trim();
  await loadSettings();
}
async function onSave() {
  try { await save(); show(true, "Tersimpan. Menghubungkan ulang…"); } catch (e) { show(false, String(e)); }
}
async function onTest() {
  testing.value = true;
  show(true, "Menguji…");
  try { await save(); show(true, await invoke("test_connection")); } catch (e) { show(false, String(e)); }
  testing.value = false;
}

const simOpts = () => [{ sub_id: null, title: "Tidak meneruskan", carrier: "SMS di HP ini tidak dikirim ke grup" },
  ...(sims.value.sims || []).map((o) => ({ ...o, title: `SIM ${o.slot} · ${o.label}` }))];
function simWarn() {
  const i = sims.value;
  if (!i.permission) return "Izin SMS/telepon belum diberikan. Buka ulang aplikasi dan izinkan, atau aktifkan di Setelan > Aplikasi.";
  if ((i.targets || []).some((t) => !(i.sims || []).some((x) => x.sub_id === t))) return "Ada SIM terpilih yang tidak terdeteksi (dilepas/diganti). SMS-nya tidak diteruskan sampai dipilih ulang.";
  return "";
}
// Several SIMs can be forwarded; "Tidak meneruskan" (subId null) clears them all.
const isOn = (subId) => (subId == null ? !(sims.value.targets || []).length : (sims.value.targets || []).includes(subId));
async function pickSim(subId) {
  const cur = sims.value.targets || [];
  const subIds = subId == null ? [] : cur.includes(subId) ? cur.filter((x) => x !== subId) : [...cur, subId];
  try {
    await invoke("set_target_sims", { subIds });
    toast(subIds.length ? `${subIds.length} SIM diteruskan` : "Penerusan SMS dimatikan");
  } catch (e) { toast(String(e)); }
  loadSims();
}

async function joinWithKey() {
  try { await save(); await applyQr(joinKey.value); joinKey.value = ""; await loadSettings(); } catch (e) { toast(String(e)); }
}
async function scanKey() {
  try { if (form.url.trim()) await save(); await applyQr(await scanQr()); await loadSettings(); } catch (e) { if (String(e) !== "cancelled") toast(String(e)); }
}
async function sendTest() {
  try { await invoke("send_test"); toast("Event tes dikirim"); } catch (e) { toast(String(e)); }
}
async function clearData() {
  if (!(await ask("Hapus data lokal?", "Semua SMS tersimpan dan antrean kirim di HP ini akan dihapus.", "Hapus"))) return;
  try { await invoke("clear_local_data"); await loadInbox(); toast("Data lokal dihapus"); } catch (e) { toast(String(e)); }
}
</script>

<template>
  <section class="sub-page">
    <header class="back-row"><button class="icon-btn" aria-label="Kembali" @click="go('profile')"><IconChevronLeft /></button><h1>Pengaturan Koneksi</h1></header>

    <div class="card form">
      <label>Nama perangkat ini<input v-model="form.name" placeholder="mis. HP Kurob" autocomplete="off"></label>
      <p class="hint" style="margin:0">Terlihat oleh perangkat lain di grup.</p>
    </div>

    <div class="card form">
      <label>URL Relay<input v-model="form.url" type="url" inputmode="url" placeholder="wss://simrelay.akun.workers.dev/v1/ws" autocapitalize="off" spellcheck="false"></label>
      <label>Device ID<input v-model="form.id" autocapitalize="off" spellcheck="false"></label>
      <p class="presence link-state" :class="link.cls"><i></i><span>{{ link.text }}</span></p>
      <button v-if="state.status.joined" class="btn ghost danger" @click="disconnect"><IconPlugConnectedX /> Putuskan</button>
      <button v-else class="btn" @click="scanKey"><IconScan /> Pindai QR untuk menyambung</button>
      <div class="actions">
        <button class="btn" @click="onSave">Simpan</button>
        <button class="btn ghost" :disabled="testing" @click="onTest">Tes koneksi</button>
      </div>
      <p class="result" :class="result.ok ? 'ok' : 'bad'" role="status">{{ result.text }}</p>
    </div>

    <div class="card form stack">
      <p class="hint" style="margin:0">{{ state.status.joined ? "HP ini sudah bergabung ke grup (token tersimpan)." : "Belum bergabung. Pindai QR di atas (URL relay ikut terisi otomatis), atau ketik kunci dari halaman Worker." }}</p>
      <label>Atau ketik kunci<input v-model="joinKey" placeholder="32 karakter dari halaman Worker" autocapitalize="off" autocomplete="off" spellcheck="false" maxlength="200"></label>
      <button class="btn" :disabled="!joinKey.trim()" @click="joinWithKey"><IconKey /> Gabung dengan kunci</button>
    </div>

    <h2 class="sec">SIM yang diteruskan</h2>
    <div class="card form">
      <p class="hint">Hanya SMS yang masuk ke SIM yang dicentang yang dikirim ke semua perangkat lain di grup. Bisa lebih dari satu SIM. SMS ke SIM lain tidak pernah diteruskan. Di HP penerima biarkan "Tidak meneruskan".</p>
      <div class="sim-list" role="group" aria-label="SIM yang diteruskan">
        <button v-for="o in simOpts()" :key="o.sub_id ?? 'none'" class="sim-opt" :class="{ on: isOn(o.sub_id ?? null), multi: o.sub_id != null }"
          :role="o.sub_id == null ? 'radio' : 'checkbox'" :aria-checked="isOn(o.sub_id ?? null)" @click="pickSim(o.sub_id ?? null)">
          <i></i><span><b>{{ o.title }}</b><small>{{ o.carrier }}</small></span>
        </button>
      </div>
      <p class="result bad">{{ simWarn() }}</p>
    </div>

    <button class="btn ghost btn-test-send" @click="sendTest">Kirim event tes ke grup</button>
    <button class="btn ghost danger" @click="clearData">Hapus data lokal (inbox &amp; antrean)</button>
  </section>
</template>
