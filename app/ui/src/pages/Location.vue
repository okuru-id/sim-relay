<script setup>
import { ref, computed, watch, onMounted, onUnmounted, nextTick } from "vue";
import L from "leaflet";
import "leaflet/dist/leaflet.css";
import "maplibre-gl/dist/maplibre-gl.css";
import "@maplibre/maplibre-gl-leaflet";
import { IconFocusCentered, IconRefresh, IconMapPin, IconDeviceMobile, IconChevronRight } from "@tabler/icons-vue";
import { state, members, memberName, ago, invoke, toast, isDark } from "../store.js";

// Everyone shown on the map: the other members, then this phone (desktop has no GPS, so it only views).
const desktop = document.documentElement.classList.contains("desktop");
const people = computed(() => [
  ...members.value.map((m) => ({ id: m.device_id, name: memberName(m) })),
  ...(desktop ? [] : [{ id: state.myId, name: `${state.myName || "HP ini"} (saya)`, me: true }]),
]);
const sel = ref(0);
const cur = computed(() => people.value[sel.value] || people.value[0]);
const locOf = (id) => state.locations[id];
const hasFix = (l) => l && typeof l.lat === "number";
const curLoc = computed(() => locOf(cur.value?.id));
const sharing = (p) => (p.me ? state.shareLocation : !!locOf(p.id) && !locOf(p.id).off);
const subText = computed(() => {
  const l = curLoc.value;
  if (cur.value?.me && !state.shareLocation) return "Berbagi lokasi HP ini mati";
  if (!l) return "Belum ada lokasi";
  if (l.off) return `Berbagi lokasi dimatikan · ${ago(l.at)}`;
  return `Diperbarui ${ago(l.at)}`;
});
const anyFix = computed(() => people.value.some((p) => hasFix(locOf(p.id))));

const mapEl = ref(null);
let map, layer, tiles;
// OpenFreeMap vector styles (OSM data, no key): "bright" for light mode.
const styleUrl = () => `https://tiles.openfreemap.org/styles/${isDark.value ? "dark" : "bright"}`;
const PIN = '<svg viewBox="0 0 28 40" aria-hidden="true"><path d="M14 0C6.3 0 0 6.3 0 14c0 10.5 14 26 14 26s14-15.5 14-26C28 6.3 21.7 0 14 0z"/></svg>';
const pinIcon = (p, on) => p.me
  ? L.divIcon({ className: "", html: '<span class="loc-me"></span>', iconSize: [22, 22], iconAnchor: [11, 11] })
  : L.divIcon({ className: "", html: `<span class="loc-pin${on ? " on" : ""}">${PIN}<b>${p.name.slice(0, 1).toUpperCase()}</b></span>`, iconSize: [28, 40], iconAnchor: [14, 40] });
function draw(fit) {
  if (!map) return;
  layer.clearLayers();
  const pts = [];
  people.value.forEach((p, i) => {
    const l = locOf(p.id);
    if (!hasFix(l)) return;
    const at = [l.lat, l.lon];
    pts.push(at);
    if (l.acc) L.circle(at, { radius: l.acc, className: "loc-acc-ring", interactive: false }).addTo(layer);
    L.marker(at, { icon: pinIcon(p, i === sel.value), zIndexOffset: i === sel.value ? 1000 : 0 })
      .on("click", () => (sel.value = i))
      .addTo(layer);
  });
  if (fit && pts.length) map.fitBounds(pts, { padding: [60, 60], maxZoom: 16 });
}
function focusCur() {
  const l = curLoc.value;
  if (map && hasFix(l)) map.flyTo([l.lat, l.lon], Math.max(map.getZoom(), 15));
}
async function askFresh() {
  try { await invoke("request_locations"); toast("Meminta lokasi terbaru…"); } catch (e) { toast(String(e)); }
}
async function toggleShare() {
  const on = !state.shareLocation;
  try {
    await invoke("set_share_location", { on });
    state.shareLocation = on;
    toast(on ? "Berbagi lokasi aktif. Izinkan akses lokasi \"Selalu\" agar tetap terkirim saat aplikasi ditutup." : "Berbagi lokasi dimatikan");
  } catch (e) { toast(String(e)); }
}

onMounted(async () => {
  await nextTick();
  map = L.map(mapEl.value, { zoomControl: false, attributionControl: true }).setView([-2.5, 118], 4); // Indonesia
  tiles = L.maplibreGL({ style: styleUrl(), attribution: '<a href="https://openfreemap.org">OpenFreeMap</a> © OpenStreetMap' }).addTo(map);
  layer = L.layerGroup().addTo(map);
  draw(true);
});
onUnmounted(() => map?.remove());
watch(() => state.locations, () => draw(false), { deep: true });
watch(isDark, () => tiles?.getMaplibreMap().setStyle(styleUrl()));
watch(sel, () => { draw(false); focusCur(); });
</script>

<template>
  <section>
    <header><h1>Lokasi Keluarga</h1><p class="sub">Pantau posisi &amp; keamanan keluarga</p></header>
    <div class="map">
      <div ref="mapEl" class="map-leaflet"></div>
      <div class="map-tools">
        <button class="icon-btn solid" aria-label="Tampilkan semua" @click="draw(true)"><IconFocusCentered /></button>
        <button class="icon-btn solid" aria-label="Minta lokasi terbaru" @click="askFresh"><IconRefresh /></button>
      </div>
      <div v-if="!anyFix" class="map-empty"><IconMapPin /><p>Belum ada lokasi.<br>Anggota perlu mengaktifkan <b>Berbagi Lokasi</b> di HP-nya.</p></div>
      <div v-if="cur" class="loc-card">
        <div v-if="people.length > 1" class="loc-tabs" role="tablist">
          <button v-for="(p, i) in people" :key="p.id" class="chip" :class="{ active: i === sel }" role="tab" :aria-selected="i === sel" @click="sel = i">{{ p.name }}</button>
        </div>
        <div class="loc-top">
          <span class="peer-phone sm"><IconDeviceMobile /></span>
          <div><b>{{ cur.name }}</b><small>{{ subText }}</small></div>
          <span class="pill loc-share" :class="{ muted: !sharing(cur) }"><i></i>{{ sharing(cur) ? "Lokasi aktif" : "Lokasi mati" }}</span>
        </div>
        <button class="loc-acc" :disabled="!hasFix(curLoc)" @click="focusCur">
          <IconMapPin /><span>{{ hasFix(curLoc) ? `Akurasi ±${Math.round(curLoc.acc || 0)} m` : "Akurasi –" }}</span><IconChevronRight class="chev" />
        </button>
        <button v-if="cur.me" class="btn loc-btn" :class="{ ghost: state.shareLocation }" @click="toggleShare">
          {{ state.shareLocation ? "Matikan berbagi lokasi" : "Bagikan lokasi HP ini" }}
        </button>
      </div>
    </div>
  </section>
</template>
