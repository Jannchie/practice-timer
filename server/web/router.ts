// The pages and who may open them. `bare`: a page of its own, without the sidebar (sign-in, the
// app's device approval); `auth`: signed in only, otherwise sign in first and come back.
import { createRouter, createWebHistory } from "vue-router";
import { ensureLoaded, me } from "./account.ts";

declare module "vue-router" {
  interface RouteMeta {
    bare?: boolean;
    auth?: boolean;
  }
}

export const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: "/", name: "signIn", component: () => import("./pages/SignInPage.vue"), meta: { bare: true } },
    { path: "/device", component: () => import("./pages/DevicePage.vue"), meta: { bare: true, auth: true } },
    { path: "/overview", component: () => import("./pages/OverviewPage.vue"), meta: { auth: true } },
    { path: "/embeds", component: () => import("./pages/EmbedsPage.vue"), meta: { auth: true } },
    { path: "/computers", component: () => import("./pages/ComputersPage.vue"), meta: { auth: true } },
    { path: "/settings", component: () => import("./pages/SettingsPage.vue"), meta: { auth: true } },
    // The desktop app opens /me
    { path: "/me", redirect: "/overview" },
    { path: "/:rest(.*)*", redirect: "/" },
  ],
});

router.beforeEach(async (to) => {
  await ensureLoaded().catch(() => {});
  if (to.meta.auth && !me.value) return { name: "signIn", query: { next: to.fullPath } };
  if (to.name === "signIn" && me.value) return safeNext(to.query.next);
});

/** Where to go after signing in: only a path on this site. */
export function safeNext(next: unknown): string {
  return typeof next === "string" && next.startsWith("/") && !next.startsWith("//") ? next : "/overview";
}
