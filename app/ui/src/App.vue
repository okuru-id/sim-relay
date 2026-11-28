<script setup>
import { IconHome, IconMessage, IconMapPin, IconUser } from "@tabler/icons-vue";
import { state, go } from "./store.js";
import Home from "./pages/Home.vue";
import Sms from "./pages/Sms.vue";
import Location from "./pages/Location.vue";
import Profile from "./pages/Profile.vue";
import Connection from "./pages/Connection.vue";

const pages = { home: Home, sms: Sms, location: Location, profile: Profile, connection: Connection };
const tabs = [
  { id: "home", label: "Beranda", icon: IconHome },
  { id: "sms", label: "SMS", icon: IconMessage },
  { id: "location", label: "Lokasi", icon: IconMapPin },
  { id: "profile", label: "Profil", icon: IconUser },
];
const tabOf = { connection: "profile" };
</script>

<template>
  <main>
    <component :is="pages[state.page]" class="page" />
  </main>
  <nav class="tabs">
    <button v-for="t in tabs" :key="t.id" :class="{ active: (tabOf[state.page] || state.page) === t.id }" @click="go(t.id)">
      <component :is="t.icon" /><span>{{ t.label }}</span>
    </button>
  </nav>
  <div v-if="state.toast" class="toast" role="status">{{ state.toast }}</div>
</template>
