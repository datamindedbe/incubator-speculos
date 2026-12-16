<script setup lang="ts">
// Dark closing slide for the big ideas.
defineProps<{ tag?: string }>()
</script>

<template>
  <div class="slidev-layout vision">
    <div v-if="tag" class="vision-tag">{{ tag }}</div>
    <slot />
    <DmFooter page dark />
  </div>
</template>

<style scoped>
.vision { position: relative; background: radial-gradient(circle at 85% 0%, #3a2db0 0%, #1c1660 35%, #080635 75%); color: #fff; padding: 1.6rem 3.2rem; overflow: hidden; }
.vision-tag { text-align: right; font-size: 0.65rem; color: #cacdf9; text-transform: uppercase; letter-spacing: 0.08em; min-height: 1.4rem; }
.vision :deep(h1) { color: #fff; margin: 0 0 1.2rem; }
</style>
