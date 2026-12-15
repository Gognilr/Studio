<script setup lang="ts">
defineProps<{
  statusText: string;
  statusTone?: 'normal' | 'ok' | 'warn' | 'block';
  backLabel?: string | null;
  primaryLabel: string;
  primaryDisabled?: boolean;
  secondaryHint?: string | null;
}>();

const emit = defineEmits<{
  back: [];
  primary: [];
}>();
</script>

<template>
  <footer class="status-footer" role="contentinfo">
    <div class="footer-left">
      <button
        v-if="backLabel"
        type="button"
        class="btn-secondary"
        @click="emit('back')"
      >
        {{ backLabel }}
      </button>
      <div class="footer-status" role="status" aria-live="polite">
        <span class="status-dot" :class="statusTone ?? 'normal'" aria-hidden="true" />
        <span class="status-msg">{{ statusText }}</span>
        <span v-if="secondaryHint" class="status-hint">{{ secondaryHint }}</span>
      </div>
    </div>

    <div class="footer-right">
      <button
        type="button"
        class="btn-primary primary-cta"
        :disabled="primaryDisabled"
        @click="emit('primary')"
      >
        {{ primaryLabel }}
      </button>
    </div>
  </footer>
</template>

<style scoped>
.status-footer {
  min-height: 76px;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: clamp(12px, 2.4vw, 36px);
  padding: 10px var(--window-gutter);
  background: var(--surface-chrome);
  border-top: 1px solid var(--border-subtle);
}
.footer-left { display: flex; align-items: center; gap: clamp(14px, 2vw, 30px); min-width: 0; flex: 1; }
.footer-left > button { flex: none; white-space: nowrap; }
.footer-status {
  min-width: 0;
  display: grid;
  grid-template-columns: 10px minmax(0, 1fr);
  column-gap: 10px;
  align-items: baseline;
  font-size: 13px;
  line-height: 1.5;
}
.status-dot { width: 8px; height: 8px; border-radius: 50%; align-self: center; background: var(--text-secondary); }
.status-dot.ok { background: var(--status-ok); }
.status-dot.warn { background: var(--status-warn); }
.status-dot.block { background: var(--status-block); }
.status-msg { color: var(--text-primary); overflow-wrap: anywhere; }
.status-hint { grid-column: 2; color: var(--text-secondary); overflow-wrap: anywhere; }
.footer-right { flex: none; }
.primary-cta { min-width: 164px; white-space: nowrap; }
.footer-at-start .primary-cta {
  background: var(--surface-panel);
  border-color: var(--border-subtle);
  color: var(--text-primary);
}
.footer-at-start .primary-cta:hover:not(:disabled) { background: var(--surface-track); border-color: var(--accent-border); }
@media (max-height: 730px) { .status-footer { min-height: 65px; padding-block: 7px; } }
@media (max-width: 760px) {
  .footer-left { flex-wrap: wrap; row-gap: 6px; }
  .footer-status { width: 100%; }
  .primary-cta { min-width: 120px; }
}
</style>
