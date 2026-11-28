<script setup>
import { IconCurrentLocation, IconStack2, IconMapPin, IconDeviceMobile, IconChevronRight } from "@tabler/icons-vue";
import { peerLabel } from "../store.js";
</script>

<template>
  <section>
    <header><h1>Lokasi Keluarga</h1><p class="sub">Pantau posisi &amp; keamanan keluarga</p></header>
    <div class="map">
      <svg class="map-art" viewBox="0 0 400 600" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
        <rect class="m-ground" width="400" height="600"/>
        <g class="m-block">
          <rect x="150" y="20" width="60" height="50" rx="6"/><rect x="225" y="30" width="70" height="45" rx="6"/><rect x="310" y="15" width="80" height="60" rx="6"/>
          <rect x="230" y="110" width="55" height="60" rx="6"/><rect x="300" y="160" width="90" height="55" rx="6"/>
          <rect x="150" y="300" width="70" height="55" rx="6"/><rect x="240" y="330" width="60" height="50" rx="6"/><rect x="315" y="300" width="75" height="70" rx="6"/>
          <rect x="20" y="380" width="80" height="60" rx="6"/><rect x="200" y="420" width="70" height="60" rx="6"/><rect x="290" y="400" width="100" height="70" rx="6"/>
          <rect x="20" y="480" width="90" height="70" rx="6"/><rect x="140" y="510" width="80" height="70" rx="6"/><rect x="250" y="500" width="70" height="80" rx="6"/><rect x="335" y="490" width="60" height="90" rx="6"/>
        </g>
        <path class="m-park" d="M10 90c30-20 90-15 110 10s15 90-10 120-80 25-100 0S-10 110 10 90z"/>
        <path class="m-lake" d="M25 150c10-14 40-16 55-4s10 34-8 40-44 4-50-10 0-18 3-26z"/>
        <g class="m-tree"><circle cx="40" cy="110" r="7"/><circle cx="95" cy="125" r="6"/><circle cx="100" cy="200" r="7"/><circle cx="60" cy="215" r="6"/><circle cx="355" cy="260" r="8"/><circle cx="175" cy="460" r="7"/></g>
        <g class="m-road">
          <path d="M-20 260C80 250 160 240 260 200S380 120 420 110"/>
          <path d="M200 -20C210 80 250 140 260 200S230 330 200 400 120 560 110 620"/>
          <path d="M-20 470C80 460 150 400 200 400S330 430 420 380"/>
          <path d="M130 -20C135 100 140 220 140 300"/>
        </g>
        <circle class="m-round" cx="260" cy="200" r="22"/>
        <circle class="m-round-in" cx="260" cy="200" r="10"/>
      </svg>
      <div class="map-tools">
        <button class="icon-btn solid" aria-label="Posisi saya"><IconCurrentLocation /></button>
        <button class="icon-btn solid" aria-label="Lapisan peta"><IconStack2 /></button>
      </div>
      <div class="map-empty"><IconMapPin /><p>Belum ada check-in lokasi.<br>Pasangan perlu mengaktifkan <b>Berbagi Lokasi</b> di HP-nya.</p></div>
      <div class="loc-card">
        <div class="loc-top">
          <span class="peer-phone sm"><IconDeviceMobile /></span>
          <div><b>{{ peerLabel }}</b><small>Belum ada check-in</small></div>
          <span class="pill muted loc-share"><i></i>Berbagi Lokasi<br>Nonaktif</span>
        </div>
        <div class="loc-acc"><IconMapPin /><span>Akurasi –</span><IconChevronRight class="chev" /></div>
      </div>
    </div>
  </section>
</template>
