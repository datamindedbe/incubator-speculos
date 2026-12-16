<script setup lang="ts">
defineProps<{ kind: 'regrow' | 'fork' | 'hundred' | 'talk' }>()
// Dots that a design can no longer serve. Illustration only, not data.
const closed = new Set([7, 8, 9, 17, 18, 19, 28, 29, 39, 43, 66, 80, 81, 90, 91, 92])
const wave = [10, 22, 38, 18, 52, 30, 64, 40, 24, 46, 16, 8]
</script>

<template>
  <svg viewBox="0 0 150 150" fill="none" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <g v-if="kind === 'regrow'">
      <path d="M75 30 V44 M75 44 H33 V52 M75 44 H117 V52" stroke="#cacdf9" stroke-width="2" />
      <rect x="55" y="8" width="40" height="22" rx="5" fill="#8f7bff" />
      <rect x="14" y="52" width="38" height="20" rx="5" stroke="#fff" stroke-width="2" />
      <rect x="98" y="52" width="38" height="20" rx="5" stroke="#fff" stroke-width="2" />
      <g stroke="#cacdf9" stroke-width="3" stroke-dasharray="1 7" opacity="0.55">
        <path d="M14 96 H52 M14 108 H42 M14 120 H56 M14 132 H36" />
      </g>
      <path d="M64 114 H84 M78 108 L84 114 L78 120" stroke="#fff" stroke-width="2" />
      <g stroke="#8f7bff" stroke-width="4">
        <path d="M96 96 H134 M102 108 H128 M102 120 H136 M96 132 H118" />
      </g>
    </g>
    <g v-else-if="kind === 'fork'">
      <g stroke="#cacdf9" stroke-width="2" stroke-dasharray="4 5" opacity="0.7">
        <path d="M30 75 C60 75 56 26 90 26" /><path d="M30 75 C60 75 56 124 90 124" />
        <rect x="90" y="12" width="46" height="28" rx="5" /><rect x="90" y="110" width="46" height="28" rx="5" />
      </g>
      <circle cx="102" cy="75" r="46" fill="#8f7bff" opacity="0.18" />
      <path d="M30 75 H86" stroke="#8f7bff" stroke-width="4" />
      <rect x="86" y="56" width="54" height="38" rx="6" fill="#8f7bff" />
      <path d="M102 75 L110 83 L125 67" stroke="#fff" stroke-width="3.5" />
      <circle cx="24" cy="75" r="10" fill="#fff" />
    </g>
    <g v-else-if="kind === 'hundred'">
      <template v-for="i in 100" :key="i">
        <circle :cx="12 + ((i - 1) % 10) * 14" :cy="12 + Math.floor((i - 1) / 10) * 14" r="4.4"
          :fill="closed.has(i - 1) ? 'none' : '#8f7bff'" :stroke="closed.has(i - 1) ? '#fff' : '#8f7bff'" stroke-width="1.5" />
      </template>
    </g>
    <g v-else>
      <path v-for="(h, i) in wave" :key="i" :d="`M${8 + i * 6} ${40 - h / 3} V${40 + h / 3}`" stroke="#8f7bff" stroke-width="3.5" />
      <path d="M12 96 C30 93 52 95 72 94 C74 104 73 116 74 126 C54 128 32 126 11 128 C10 116 13 106 12 96 Z" stroke="#fff" stroke-width="2" />
      <path d="M22 112 C30 106 36 118 44 111 C50 106 56 116 64 110" stroke="#cacdf9" stroke-width="2" />
      <path d="M78 40 H96 M78 111 H96 M96 75 V32 H106 M96 75 H106 M96 75 V118 H106" stroke="#cacdf9" stroke-width="2" />
      <rect x="106" y="20" width="36" height="24" rx="5" fill="#8f7bff" />
      <rect x="106" y="63" width="36" height="24" rx="5" stroke="#fff" stroke-width="2" />
      <rect x="106" y="106" width="36" height="24" rx="5" stroke="#cacdf9" stroke-width="2" stroke-dasharray="4 5" />
    </g>
  </svg>
</template>
