<script setup lang="ts">
// The numbers the badges show, and the calendar as others see it
import { computed } from "vue";
import { me, METRIC_NAMES, METRICS } from "../account.ts";

const user = computed(() => me.value!);
// The public address is cached for a few minutes; the latest upload in the address shows a new upload at once
const calendar = computed(() => {
  const latest = Math.max(0, ...user.value.devices.map((d) => d.uploadedAt ?? 0));
  return `/u/${user.value.handle}/calendar.svg?v=${latest}`;
});
</script>

<template>
  <div class="page">
    <header class="page-header">
      <div class="page-header__title">
        <h1 class="page-title">Overview</h1>
        <span class="page-header__meta">@{{ user.handle }}</span>
      </div>
    </header>

    <div class="page-body">
      <div v-if="!user.stats" class="empty-state">
        <span class="empty-icon"><span class="i-jannchie-chart-column" aria-hidden="true" /></span>
        <p class="empty-title">No practice time yet</p>
        <p class="empty-text">In the practice timer's tray menu, choose "Share statistics…", or run <code class="kbd">practice-timer share</code>.</p>
      </div>

      <template v-else>
        <div class="stats">
          <div v-for="m in METRICS" :key="m" class="panel stat">
            <div class="stat__label">{{ METRIC_NAMES[m] }}</div>
            <div class="stat__value">
              <template v-if="m === 'streak'">{{ user.stats[m] }}<span class="stat__unit">{{ user.stats[m] === "1" ? "day" : "days" }}</span></template>
              <template v-else>{{ user.stats[m] }}</template>
            </div>
          </div>
        </div>

        <section class="section">
          <div class="section-head"><h2 class="section-title">Past year</h2></div>
          <div class="panel year"><img :src="calendar" alt="Practice calendar"></div>
        </section>
      </template>
    </div>
  </div>
</template>

<style scoped>
.stats {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(9.5rem, 1fr));
  gap: 0.75rem;
  margin-bottom: 2rem;
}

/* The calendar is a picture of a fixed width: it scrolls sideways when the panel is narrower */
.year {
  padding: 1rem;
  overflow-x: auto;
}

.year img {
  display: block;
  max-width: none;
  margin-inline: auto;
}
</style>
