<script setup lang="ts">
// The computers that upload practice time; removing one deletes what it uploaded
import { useConfirm, useToast } from "@roku-ui/vue";
import { computed } from "vue";
import { me, message, refresh, type Device } from "../account.ts";

const { confirm } = useConfirm();
const toast = useToast();
const devices = computed(() => me.value!.devices);

const day = (time: number) => new Date(time).toISOString().slice(0, 10);

async function remove(device: Device) {
  const yes = await confirm({
    title: `Remove ${device.name}?`,
    message: "Its uploaded practice time is deleted. It can be shared again from the app.",
    confirmLabel: "Remove",
    danger: true,
  });
  if (!yes) return;
  try {
    const response = await fetch("/api/me/devices/remove", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ id: device.id }),
    });
    if (!response.ok) throw new Error("Could not remove it.");
    await refresh();
  } catch (e) {
    toast.show({ message: message(e), tone: "danger" });
  }
}
</script>

<template>
  <div class="page">
    <header class="page-header">
      <div class="page-header__title">
        <h1 class="page-title">Computers</h1>
        <span v-if="devices.length" class="page-header__meta num">{{ devices.length }}</span>
      </div>
    </header>

    <div class="page-body">
      <div v-if="!devices.length" class="empty-state">
        <span class="empty-icon"><span class="i-jannchie-monitor" aria-hidden="true" /></span>
        <p class="empty-title">No computers yet</p>
        <p class="empty-text">In the practice timer's tray menu, choose "Share statistics…".</p>
      </div>

      <ul v-else class="list">
        <li v-for="device in devices" :key="device.id" class="list-row">
          <span class="device-icon"><span class="i-jannchie-monitor" aria-hidden="true" /></span>
          <div class="list-row__main">
            <p class="list-row__title">{{ device.name }}</p>
            <p class="list-row__sub num">{{ device.uploadedAt ? `Last upload ${day(device.uploadedAt)}` : "No upload yet" }}</p>
          </div>
          <div class="list-row__actions">
            <button type="button" class="icon-btn" :aria-label="`Remove ${device.name}`" title="Remove" @click="remove(device)">
              <span class="i-jannchie-trash" aria-hidden="true" />
            </button>
          </div>
        </li>
      </ul>
    </div>
  </div>
</template>

<style scoped>
.device-icon {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  justify-content: center;
  width: 2.25rem;
  height: 2.25rem;
  border-radius: var(--radius-md);
  background: var(--fill);
  font-size: 1.0625rem;
  color: var(--text-2);
}

/* A list of two or three rows: the action stays visible */
.list-row__actions {
  opacity: 1;
}
</style>
