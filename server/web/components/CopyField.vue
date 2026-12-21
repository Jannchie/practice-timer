<script setup lang="ts">
// A piece of text to take away (an address, Markdown) and its copy button
import { RButton, useCopy } from "@roku-ui/vue";

defineProps<{ label: string; value: string }>();

const { copied, copy } = useCopy();
</script>

<template>
  <div class="field">
    <span class="field__label">{{ label }}</span>
    <div class="copy">
      <code class="copy__value">{{ value }}</code>
      <RButton size="sm" :icon="copied ? 'i-jannchie-check' : 'i-jannchie-copy'" @click="copy(value)">
        <span aria-live="polite">{{ copied ? "Copied" : "Copy" }}</span>
      </RButton>
    </div>
  </div>
</template>

<style scoped>
.copy {
  display: flex;
  align-items: flex-start;
  gap: 0.5rem;
}

.copy__value {
  flex: 1;
  min-width: 0;
  padding: 0.375rem 0.625rem;
  border-radius: var(--radius-md);
  background: var(--fill);
  font-family: var(--font-mono);
  font-size: 0.75rem;
  line-height: 1.5;
  color: var(--text-2);
  overflow-wrap: anywhere;
  user-select: all;
}
</style>
