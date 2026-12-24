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
      <defs>
        <linearGradient id="zhike-brand-bg" x1="2" y1="2" x2="30" y2="30" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stop-color="#38bdf8" />
          <stop offset="52%" stop-color="#0ea5e9" />
          <stop offset="100%" stop-color="#2563eb" />
        </linearGradient>
      </defs>
      <rect
        x="1.5"
        y="1.5"
        width="29"
        height="29"
        rx="8.5"
        fill="url(#zhike-brand-bg)"
      />
      <rect
        x="2"
        y="2"
        width="28"
        height="28"
        rx="8"
        stroke="rgba(255,255,255,0.34)"
        stroke-width="1"
      />
      <path
        d="M7.5 18.5C9.8 18.5 10.3 11.2 12.6 11.2C14.9 11.2 15.3 21.2 17.6 21.2C19.9 21.2 20.5 13.4 22.8 13.4C23.7 13.4 24.2 16 25 16"
        stroke="#ffffff"
        stroke-width="2.4"
        stroke-linecap="round"
        stroke-linejoin="round"
      />
      <circle cx="24.2" cy="8.2" r="2.6" fill="#fb923c" stroke="#ffffff" stroke-width="1.2" />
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
        stroke="var(--brand-mark)"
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
