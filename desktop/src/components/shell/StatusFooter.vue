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
  height: var(--footer-height);
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-4);
  padding: 0 var(--space-5);
  background: var(--surface-chrome);
  border-top: 1px solid var(--border-subtle);
}

.footer-left {
  display: flex;
  align-items: center;
  gap: var(--space-4);
  min-width: 0;
  flex: 1;
}

.footer-status {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.status-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--accent-primary);
}

.status-dot.ok {
  background: var(--status-ok);
}

.status-dot.warn {
  background: var(--status-warn);
}

.status-dot.block {
  background: var(--status-block);
}

.status-msg {
  color: var(--text-primary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.status-hint {
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.footer-right {
  flex-shrink: 0;
}

.primary-cta {
  min-width: 144px;
}

@media (max-width: 760px) {
  .status-footer {
    padding: 0 var(--space-3);
    gap: var(--space-2);
  }
  .status-hint {
    display: none;
  }
  .primary-cta {
    min-width: 112px;
    padding: 0 var(--space-4);
  }
}
</style>
