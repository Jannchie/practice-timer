<script setup lang="ts">
// The shell, as roku-ui's .shell: a sidebar and the page in a panel beside it. A narrow window
// reduces the sidebar to icons; a phone has no sidebar but a tab bar at the bottom.
// Sign-in and device approval are pages of their own (bare), without the shell.
import { RConfirmHost, RToastHost, useMediaQuery, useScheme } from "@roku-ui/vue";
import { ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { me } from "./account.ts";

useScheme();
const route = useRoute();
const router = useRouter();

// Nothing until the first navigation (and who is signed in) is settled: no flash of the sign-in page
const ready = ref(false);
router.isReady().then(() => (ready.value = true));

const items = [
  { to: "/overview", label: "Overview", icon: "i-jannchie-chart-column" },
  { to: "/embeds", label: "Badges", icon: "i-jannchie-award" },
  { to: "/computers", label: "Computers", icon: "i-jannchie-monitor" },
];
const footer = [{ to: "/settings", label: "Settings", icon: "i-jannchie-settings" }];
const current = (to: string) => route.path === to;

const rail = useMediaQuery("(max-width: 1023.98px)");
</script>

<template>
  <div v-if="!ready" class="boot">
    <span class="spinner" aria-label="Loading" />
  </div>

  <RouterView v-else-if="route.meta.bare" />

  <div v-else-if="me" class="shell" style="--sidebar-w: 14rem">
    <aside class="shell__side" :class="{ 'shell__side--rail': rail }">
      <RouterLink to="/overview" class="brand" aria-label="Practice">
        <span class="brand__mark"><span class="i-jannchie-guitar-pick" aria-hidden="true" /></span>
        <span class="brand__name">Practice</span>
      </RouterLink>
      <nav class="sidebar-nav">
        <RouterLink v-for="item in items" :key="item.to" :to="item.to" class="nav-item" :class="{ 'is-active': current(item.to) }" :aria-current="current(item.to) ? 'page' : undefined" :aria-label="item.label" :title="item.label">
          <span class="nav-item__icon" :class="item.icon" aria-hidden="true" />
          <span class="nav-item__label">{{ item.label }}</span>
        </RouterLink>
      </nav>
      <nav class="sidebar-nav sidebar-nav--footer">
        <RouterLink v-for="item in footer" :key="item.to" :to="item.to" class="nav-item" :class="{ 'is-active': current(item.to) }" :aria-current="current(item.to) ? 'page' : undefined" :aria-label="item.label" :title="item.label">
          <span class="nav-item__icon" :class="item.icon" aria-hidden="true" />
          <span class="nav-item__label">{{ item.label }}</span>
        </RouterLink>
      </nav>
    </aside>

    <main class="shell__panel main">
      <RouterView />
    </main>

    <nav class="shell__bottom tabbar" aria-label="Navigation">
      <RouterLink v-for="item in [...items, ...footer]" :key="item.to" :to="item.to" class="tab" :class="{ 'is-active': current(item.to) }" :aria-current="current(item.to) ? 'page' : undefined">
        <span class="tab__icon"><span :class="item.icon" aria-hidden="true" /></span>
        <span class="tab__label">{{ item.label }}</span>
      </RouterLink>
    </nav>
  </div>

  <RToastHost />
  <RConfirmHost confirm-label="Confirm" cancel-label="Cancel" />
</template>

<style scoped>
.boot {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 100dvh;
}

.main {
  overflow-x: hidden;
  scrollbar-gutter: stable;
}

.shell__side {
  gap: 0.75rem;
}

.shell__side--rail {
  align-items: stretch;
}

.brand {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  justify-content: center;
  gap: 0.625rem;
  height: 2.5rem;
  border-radius: var(--radius-md);
  font-size: 0.9375rem;
  font-weight: 500;
  color: var(--text);
  text-decoration: none;
}

.brand__mark {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 1.75rem;
  height: 1.75rem;
  border-radius: var(--radius-md);
  background: var(--fill-hover);
  font-size: 1rem;
}

.brand__name {
  display: none;
}

.sidebar-nav {
  display: flex;
  flex-shrink: 0;
  flex-direction: column;
  gap: 1px;
}

.sidebar-nav--footer {
  margin-top: auto;
}

.nav-item {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 0.625rem;
  height: 2.25rem;
  border-radius: var(--radius-md);
  font-size: 0.875rem;
  font-weight: 500;
  color: var(--text-2);
  text-decoration: none;
  white-space: nowrap;
  transition:
    background-color var(--duration-fast) var(--ease),
    color var(--duration-fast) var(--ease);
}

.nav-item:hover {
  background: var(--fill-hover);
  color: var(--text);
}

.nav-item.is-active {
  background: var(--fill-active);
  color: var(--text);
}

.nav-item:focus-visible {
  outline-offset: -2px;
}

.nav-item__icon {
  flex-shrink: 0;
  font-size: 1.125rem;
}

.nav-item__label {
  display: none;
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}

@media (min-width: 1024px) {
  .brand {
    justify-content: flex-start;
    padding: 0 0.375rem;
  }

  .brand__name {
    display: block;
  }

  .nav-item {
    justify-content: flex-start;
    height: 2rem;
    padding: 0 0.625rem;
  }

  .nav-item__icon {
    font-size: 1rem;
  }

  .nav-item__label {
    display: block;
  }
}

/* The tab bar: phones only */
.tabbar {
  display: flex;
  height: calc(3.5rem + env(safe-area-inset-bottom, 0px));
  padding-inline: 0.5rem;
  border-top: 0;
  border-radius: 14px 14px 0 0;
  background: var(--pop);
}

@media (min-width: 768px) {
  .tabbar {
    display: none;
  }
}

.tab {
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 0.125rem;
  min-width: 0;
  color: var(--text-3);
  text-decoration: none;
  transition: color var(--duration-fast) var(--ease);
}

.tab__icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 3.25rem;
  height: 1.75rem;
  border-radius: var(--radius-full);
  font-size: 1.25rem;
  transition: background-color var(--duration-base) var(--ease);
}

.tab__label {
  max-width: 100%;
  overflow: hidden;
  font-size: 0.6875rem;
  font-weight: 500;
  line-height: 1.2;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tab.is-active {
  color: var(--text);
}

.tab.is-active .tab__icon {
  background: var(--fill-active);
}

.tab:focus-visible {
  outline-offset: -4px;
}
</style>
