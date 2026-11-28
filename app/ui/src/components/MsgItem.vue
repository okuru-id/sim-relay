<script setup>
import { computed } from "vue";
import { IconBuildingBank, IconAntenna, IconBolt, IconMessage, IconUrgent, IconBatteryExclamation, IconPlugConnectedX, IconMapPin } from "@tabler/icons-vue";
import { state, hhmm, maskOtp } from "../store.js";

const props = defineProps({ m: Object, compact: Boolean });
const body = computed(() => (props.m.kind === "otp" ? maskOtp(props.m.body) : props.m.body));
const look = computed(() => {
  if (props.m.kind === "sos") return { icon: IconUrgent, tone: "sos" };
  if (props.m.kind === "battery") return { icon: IconBatteryExclamation, tone: "warm" };
  if (props.m.kind === "system") return { icon: IconPlugConnectedX };
  if (props.m.kind === "place") return { icon: IconMapPin };
  const s = props.m.sender.toLowerCase();
  if (/bank|bca|bri|bni|mandiri|cimb|danamon|permata|btn|jenius|seabank|ovo|gopay|dana/.test(s)) return { icon: IconBuildingBank };
  if (/telkomsel|indosat|im3|xl|axis|tri|3care|smartfren|by\.u/.test(s)) return { icon: IconAntenna };
  if (/pln/.test(s)) return { icon: IconBolt, tone: "warm" };
  return { icon: props.m.kind === "otp" ? IconBuildingBank : IconMessage };
});
</script>

<template>
  <div class="msg" role="button" tabindex="0" @click="state.openMsg = m" @keydown.enter="state.openMsg = m">
    <span class="av" :class="look.tone"><component :is="look.icon" /></span>
    <span class="mt">
      <span class="mh"><b>{{ m.sender }}</b><time>{{ hhmm(m.at) }}</time></span>
      <span class="mb">
        <p>{{ body }}</p>
        <template v-if="m.unread"><span v-if="compact" class="unread-dot"></span><span v-else class="badge">Baru</span></template>
      </span>
      <small v-if="!compact && m.sim" class="sim">{{ m.sim }}</small>
    </span>
  </div>
</template>
