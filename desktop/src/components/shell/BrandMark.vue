<script setup lang="ts">
defineProps<{
  size?: number;
  withRibbon?: boolean;
}>();
</script>

<template>
  <span class="brand-mark-wrap">
    <svg
      class="brand-svg"
      :width="size ?? 28"
      :height="size ?? 28"
      viewBox="0 0 32 32"
      fill="none"
      aria-hidden="true"
    >
      <rect
        x="2"
        y="2"
        width="28"
        height="28"
        rx="8"
        fill="var(--surface-track)"
        stroke="var(--accent-primary)"
        stroke-width="1.75"
      />
      <path
        d="M8 18.5C10.2 18.5 10.6 11.5 12.8 11.5C15 11.5 15.4 21 17.6 21C19.8 21 20.4 13.5 22.6 13.5C23.5 13.5 24 16 24.8 16"
        stroke="var(--accent-primary)"
        stroke-width="1.75"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
      <circle cx="24.5" cy="10.5" r="2" fill="var(--status-ok)" />
    </svg>

    <svg
      v-if="withRibbon"
      class="sample-ribbon"
      viewBox="0 0 420 96"
      fill="none"
      aria-hidden="true"
    >
      <path
        d="M8 62 C 74 18, 134 86, 206 46 C 276 8, 342 74, 412 30"
        stroke="var(--accent-primary)"
        stroke-opacity="0.55"
        stroke-width="2"
        stroke-linecap="round"
      />
      <path
        d="M8 74 C 82 36, 146 92, 220 56 C 292 22, 348 82, 412 44"
        stroke="var(--status-ok)"
        stroke-opacity="0.35"
        stroke-width="1.75"
        stroke-linecap="round"
      />
    </svg>
  </span>
</template>

<style scoped>
.brand-mark-wrap {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.brand-svg {
  display: block;
  flex-shrink: 0;
}

.sample-ribbon {
  width: 100%;
  max-width: 420px;
  height: auto;
  display: block;
}
</style>
