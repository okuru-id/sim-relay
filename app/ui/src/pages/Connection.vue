<script setup>
import { ref, reactive, onMounted } from "vue";
import { IconChevronLeft, IconCopy } from "@tabler/icons-vue";
import { state, go, invoke, pref, toast, loadInbox } from "../store.js";

const form = reactive({ name: state.myName, peer: state.peerName, url: "", id: "" });
const keyEntry = ref("–");
const result = reactive({ ok: true, text: "" });
const testing = ref(false);
const sims = ref({ permission: true, sims: [], target: null });

async function loadSettings() {
  try {
    const s = await invoke("get_settings");
    form.url = s.relay_url;
    form.id = s.device_id;
    keyEntry.value = `"${s.device_id}": "${s.public_key}"`;
  } catch (e) { keyEntry.value = String(e); }
}
async function loadSims() {
  try { sims.value = await invoke("list_sims"); } catch {}
}
onMounted(() => { loadSettings(); loadSims(); });

const show = (ok, text) => Object.assign(result, { ok, text });
async function save() {
  state.myName = form.name.trim();
  state.peerName = form.peer.trim();
  pref.set("myName", state.myName);
  pref.set("peerName", state.peerName);
  await invoke("save_settings", { relayUrl: form.url, deviceId: form.id });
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

const simOpts = () => [{ sub_id: null, title: "Tidak meneruskan", carrier: "SMS di HP ini tidak dikirim ke pasangan" },
  ...(sims.value.sims || []).map((o) => ({ ...o, title: `SIM ${o.slot} · ${o.label}` }))];
function simWarn() {
  const i = sims.value;
  if (!i.permission) return "Izin SMS/telepon belum diberikan. Buka ulang aplikasi dan izinkan, atau aktifkan di Setelan > Aplikasi.";
  if (i.target != null && !(i.sims || []).some((x) => x.sub_id === i.target)) return "SIM terpilih tidak terdeteksi (dilepas/diganti). Penerusan berhenti sampai dipilih ulang.";
  return "";
}
async function pickSim(subId) {
  try {
    await invoke("set_target_sim", { subId });
    toast(subId == null ? "Penerusan SMS dimatikan" : "SIM target disimpan");
  } catch (e) { toast(String(e)); }
  loadSims();
}

async function copyKey() {
  try { await navigator.clipboard.writeText(keyEntry.value); toast("Disalin"); } catch { toast("Gagal menyalin"); }
}
async function sendTest() {
  try { await invoke("send_test"); toast("Event tes dikirim"); } catch (e) { toast(String(e)); }
}
async function clearData() {
  if (!confirm("Hapus semua SMS tersimpan dan antrean kirim di HP ini?")) return;
  try { await invoke("clear_local_data"); await loadInbox(); toast("Data lokal dihapus"); } catch (e) { toast(String(e)); }
}
</script>

<template>
  <section class="sub-page">
    <header class="back-row"><button class="icon-btn" aria-label="Kembali" @click="go('profile')"><IconChevronLeft /></button><h1>Pengaturan Koneksi</h1></header>

    <div class="card form">
      <label>Nama Anda<input v-model="form.name" placeholder="mis. Kurob" autocomplete="off"></label>
      <label>Nama perangkat pasangan<input v-model="form.peer" placeholder="mis. HP Pasangan" autocomplete="off"></label>
    </div>

    <div class="card form">
      <label>URL Relay<input v-model="form.url" type="url" inputmode="url" placeholder="wss://simrelay.akun.workers.dev/v1/ws" autocapitalize="off" spellcheck="false"></label>
      <label>Device ID<input v-model="form.id" autocapitalize="off" spellcheck="false"></label>
      <div class="actions">
        <button class="btn" @click="onSave">Simpan</button>
        <button class="btn ghost" :disabled="testing" @click="onTest">Tes koneksi</button>
      </div>
      <p class="result" :class="result.ok ? 'ok' : 'bad'" role="status">{{ result.text }}</p>
    </div>

    <h2 class="sec">SIM yang diteruskan</h2>
    <div class="card form">
      <p class="hint">Hanya SMS yang masuk ke SIM terpilih yang dikirim ke pasangan. SMS ke SIM lain tidak pernah diteruskan. Isi di HP pasangan biarkan "Tidak meneruskan".</p>
      <div class="sim-list" role="radiogroup" aria-label="SIM yang diteruskan">
        <button v-for="o in simOpts()" :key="o.sub_id ?? 'none'" class="sim-opt" :class="{ on: (o.sub_id ?? null) === (sims.target ?? null) }"
          role="radio" :aria-checked="(o.sub_id ?? null) === (sims.target ?? null)" @click="pickSim(o.sub_id ?? null)">
          <i></i><span><b>{{ o.title }}</b><small>{{ o.carrier }}</small></span>
        </button>
      </div>
      <p class="result bad">{{ simWarn() }}</p>
    </div>

    <h2 class="sec">Kunci perangkat</h2>
    <div class="card form">
      <p class="hint">Tambahkan entri ini ke secret <code>DEVICE_KEYS</code> di Worker, digabung dengan entri perangkat pasangan.</p>
      <pre>{{ keyEntry }}</pre>
      <button class="btn ghost" @click="copyKey"><IconCopy /> Salin</button>
    </div>

    <button class="btn ghost btn-test-send" @click="sendTest">Kirim event tes ke pasangan</button>
    <button class="btn ghost danger" @click="clearData">Hapus data lokal (inbox &amp; antrean)</button>
  </section>
</template>
