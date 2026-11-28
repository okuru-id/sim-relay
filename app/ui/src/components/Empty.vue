<script setup>
import { IconMessage } from "@tabler/icons-vue";
defineProps({ text: String });
</script>

<template>
  <div class="empty"><IconMessage /><p>{{ text }}</p></div>
</template>
