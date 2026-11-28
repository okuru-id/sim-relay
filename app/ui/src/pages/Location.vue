<script setup>
import { ref, computed, watch, onMounted, onUnmounted, nextTick } from "vue";
import L from "leaflet";
import "leaflet/dist/leaflet.css";
import "maplibre-gl/dist/maplibre-gl.css";
import "@maplibre/maplibre-gl-leaflet";
import { IconFocusCentered, IconRefresh, IconSun, IconMoon, IconChevronUp, IconDots, IconMapPin, IconDeviceMobile, IconChevronRight, IconMapPinPlus, IconTrash } from "@tabler/icons-vue";
import { state, members, memberName, ago, invoke, toast, isDark, pref } from "../store.js";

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
  if (cur.value?.me && !state.shareLocation) return hasFix(l) ? `Hanya terlihat di HP ini · ${ago(l.at)}` : "Mencari lokasi HP ini…";
  if (!l) return "Belum ada lokasi";
  if (l.off) return `Berbagi lokasi dimatikan · ${ago(l.at)}`;
  return `Diperbarui ${ago(l.at)}${stale(l) ? " · lokasi lama" : ""}`;
});
// PRD §9: an old fix is never presented as fresh.
const stale = (l) => hasFix(l) && state.now - l.at > 2 * 3600e3;
const EVERY = [15, 30, 60, 120];
async function setEvery(min) {
  try { await invoke("set_loc_every", { min }); state.locEvery = min; } catch (e) { toast(String(e)); }
}
// Places for "tiba di / meninggalkan" alerts (PRD F14), saved at the map centre, radius 250 m.
const placesOpen = ref(false);
const placeName = ref("");
async function addPlace() {
  const c = map.getCenter();
  try {
    state.places = [...state.places, await invoke("add_place", { name: placeName.value, lat: c.lat, lon: c.lng })];
    placeName.value = "";
    draw(false);
    toast("Tempat disimpan. Peringatan muncul saat anggota tiba atau pergi.");
  } catch (e) { toast(String(e)); }
}
async function removePlace(p) {
  await invoke("remove_place", { id: p.id }).catch(() => {});
  state.places = state.places.filter((x) => x.id !== p.id);
  draw(false);
}
const anyFix = computed(() => people.value.some((p) => hasFix(locOf(p.id))));

const mapEl = ref(null);
let map, layer, tiles;
// OpenFreeMap vector styles (OSM data, no key): "bright" for light mode.
// Map style follows the app theme until the user picks one with the map button.
const mapStyle = ref(pref.get("mapStyle"));
const mapDark = computed(() => (mapStyle.value ? mapStyle.value === "dark" : isDark.value));
const toggleMapStyle = () => pref.set("mapStyle", (mapStyle.value = mapDark.value ? "light" : "dark"));
// Collapsible overlays (remembered): the tool stack and the info card.
const toolsOpen = ref(pref.get("mapTools", "1") === "1");
const cardOpen = ref(pref.get("locCard", "1") === "1");
const toggleTools = () => pref.set("mapTools", (toolsOpen.value = !toolsOpen.value) ? "1" : "0");
const setCard = (open) => pref.set("locCard", (cardOpen.value = open) ? "1" : "0");
// Swipe the card up to open, down to fold (tap on the grip toggles).
let cardY = null, swiped = false;
const toggleCard = () => { if (!swiped) setCard(!cardOpen.value); swiped = false; };
const cardDown = (e) => { cardY = e.clientY; swiped = false; };
const cardUp = (e) => {
  if (cardY === null) return;
  const dy = e.clientY - cardY;
  cardY = null;
  if (Math.abs(dy) > 25) { swiped = true; setCard(dy < 0); setTimeout(() => (swiped = false), 300); }
};
const styleUrl = () => `https://tiles.openfreemap.org/styles/${mapDark.value ? "dark" : "bright"}`;
const PIN = '<svg viewBox="0 0 28 40" aria-hidden="true"><path d="M14 0C6.3 0 0 6.3 0 14c0 10.5 14 26 14 26s14-15.5 14-26C28 6.3 21.7 0 14 0z"/></svg>';
const pinIcon = (p, on) => p.me
  ? L.divIcon({ className: "", html: '<span class="loc-me"></span>', iconSize: [22, 22], iconAnchor: [11, 11] })
  : L.divIcon({ className: "", html: `<span class="loc-pin${on ? " on" : ""}">${PIN}<b>${p.name.slice(0, 1).toUpperCase()}</b></span>`, iconSize: [28, 40], iconAnchor: [14, 40] });
function draw(fit) {
  if (!map) return;
  layer.clearLayers();
  for (const p of state.places) {
    L.circle([p.lat, p.lon], { radius: p.r || 250, className: "loc-place", interactive: false }).addTo(layer)
      .bindTooltip(p.name, { permanent: true, direction: "center", className: "loc-place-label" });
  }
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
async function askFresh(quiet) {
  try { await invoke("request_locations"); if (!quiet) toast("Meminta lokasi terbaru…"); } catch (e) { if (!quiet) toast(String(e)); }
}
// Start on a member that has a position; with none yet, on this phone.
function pickFirst() {
  const i = people.value.findIndex((p) => !p.me && hasFix(locOf(p.id)));
  const me = people.value.findIndex((p) => p.me && hasFix(locOf(p.id)));
  if (i >= 0 || me >= 0) sel.value = i >= 0 ? i : me;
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
  pickFirst();
  draw(true);
  askFresh(true); // own fix for the map + fresh fixes from members
});
onUnmounted(() => map?.remove());
watch(() => state.locations, (_, old) => {
  const first = !Object.values(old || {}).some(hasFix); // first pin(s) arrived: pick a tab and fit the map
  if (first) pickFirst();
  draw(first);
}, { deep: true });
watch(mapDark, () => tiles?.getMaplibreMap().setStyle(styleUrl()));
watch(sel, () => { draw(false); focusCur(); });
</script>

<template>
  <section>
    <header><h1>Lokasi Keluarga</h1><p class="sub">Pantau posisi &amp; keamanan keluarga</p></header>
    <div class="map">
      <div ref="mapEl" class="map-leaflet"></div>
      <div class="map-tools">
        <button class="icon-btn solid" :aria-label="toolsOpen ? 'Sembunyikan alat peta' : 'Tampilkan alat peta'" :aria-expanded="toolsOpen" @click="toggleTools"><component :is="toolsOpen ? IconChevronUp : IconDots" /></button>
        <template v-if="toolsOpen">
          <button class="icon-btn solid" aria-label="Tampilkan semua" @click="draw(true)"><IconFocusCentered /></button>
          <button class="icon-btn solid" aria-label="Minta lokasi terbaru" @click="askFresh()"><IconRefresh /></button>
          <button class="icon-btn solid" :aria-label="mapDark ? 'Peta terang' : 'Peta gelap'" @click="toggleMapStyle"><component :is="mapDark ? IconSun : IconMoon" /></button>
          <button class="icon-btn solid" aria-label="Tempat" @click="placesOpen = true"><IconMapPinPlus /></button>
        </template>
      </div>
      <div v-if="!anyFix" class="map-empty"><IconMapPin /><p v-if="desktop">Belum ada lokasi.<br>Anggota perlu mengaktifkan <b>Berbagi Lokasi</b> di HP-nya.</p><p v-else>Mencari lokasi HP ini…<br>Pastikan GPS aktif dan izin lokasi diberikan.</p></div>
      <div v-if="cur" class="loc-card" :class="{ folded: !cardOpen }" @pointerdown="cardDown" @pointerup="cardUp" @pointercancel="cardY = null">
        <button class="loc-grip" :aria-label="cardOpen ? 'Ciutkan kartu' : 'Luaskan kartu'" :aria-expanded="cardOpen" @click="toggleCard"><i></i></button>
        <div v-if="people.length > 1" v-show="cardOpen" class="loc-tabs" role="tablist">
          <button v-for="(p, i) in people" :key="p.id" class="chip" :class="{ active: i === sel }" role="tab" :aria-selected="i === sel" @click="sel = i">{{ p.name }}</button>
        </div>
        <div class="loc-top">
          <span class="peer-phone sm"><IconDeviceMobile /></span>
          <div><b>{{ cur.name }}</b><small>{{ subText }}</small></div>
          <span class="pill loc-share" :class="{ muted: !sharing(cur) }"><i></i>{{ sharing(cur) ? "Lokasi aktif" : "Lokasi mati" }}</span>
        </div>
        <button v-show="cardOpen" class="loc-acc" :disabled="!hasFix(curLoc)" @click="focusCur">
          <IconMapPin /><span>{{ hasFix(curLoc) ? `Akurasi ±${Math.round(curLoc.acc || 0)} m` : "Akurasi –" }}</span><IconChevronRight class="chev" />
        </button>
        <div v-if="cur.me && state.shareLocation" v-show="cardOpen" class="loc-every">
          <span>Check-in tiap</span>
          <button v-for="m in EVERY" :key="m" class="chip" :class="{ active: state.locEvery === m }" @click="setEvery(m)">{{ m }}m</button>
        </div>
        <button v-if="cur.me && state.shareLocation" v-show="cardOpen" class="btn loc-btn" @click="askFresh()">Check-in sekarang</button>
        <button v-if="cur.me" v-show="cardOpen" class="btn loc-btn" :class="{ ghost: state.shareLocation }" @click="toggleShare">
          {{ state.shareLocation ? "Matikan berbagi lokasi" : "Bagikan lokasi HP ini" }}
        </button>
      </div>
    </div>
    <div v-if="placesOpen" class="sheet-bg" @click.self="placesOpen = false">
      <div class="sheet" role="dialog" aria-modal="true" aria-label="Tempat">
        <b>Tempat</b>
        <p>Peringatan muncul di HP ini saat anggota tiba di atau meninggalkan tempat (radius 250 m), dihitung dari check-in mereka.</p>
        <div v-for="p in state.places" :key="p.id" class="place-row"><IconMapPin /><span>{{ p.name }}</span><button class="icon-btn" :aria-label="`Hapus ${p.name}`" @click="removePlace(p)"><IconTrash /></button></div>
        <label>Nama tempat baru<input v-model="placeName" maxlength="40" placeholder="mis. Rumah, Sekolah"></label>
        <div class="sheet-actions">
          <button class="btn ghost" @click="placesOpen = false">Tutup</button>
          <button class="btn" :disabled="!placeName.trim()" @click="addPlace">Simpan di tengah peta</button>
        </div>
      </div>
    </div>
  </section>
</template>
