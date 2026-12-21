<script setup lang="ts">
// Sign-in methods and the account
import { RButton, useConfirm, useToast } from "@roku-ui/vue";
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import { api, createPasskey, github, hasGitHub, me, message, refresh } from "../account.ts";

const { confirm } = useConfirm();
const toast = useToast();
const router = useRouter();
const user = computed(() => me.value!);

const busy = ref<string | null>(null);
async function run(name: string, action: () => Promise<void>) {
  busy.value = name;
  try {
    await action();
  } catch (e) {
    toast.show({ message: message(e), tone: "danger" });
  } finally {
    busy.value = null;
  }
}

const addPasskey = () =>
  run("passkey", async () => {
    await createPasskey();
    toast.show({ message: "Passkey added", tone: "success" });
    await refresh();
  });

async function leave() {
  await refresh();
  await router.replace("/");
}

const signOut = () =>
  run("signout", async () => {
    await api("/sign-out", {});
    await leave();
  });

const deleteAccount = () =>
  run("delete", async () => {
    const yes = await confirm({
      title: "Delete your account?",
      message: "Your uploaded practice time and your public links are deleted. This cannot be undone.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!yes) return;
    await api("/delete-user", {});
    await leave();
  });
</script>

<template>
  <div class="page">
    <header class="page-header">
      <div class="page-header__title">
        <h1 class="page-title">Settings</h1>
      </div>
    </header>

    <div class="page-body">
      <div class="settings">
      <section class="section">
        <div class="section-head"><h2 class="section-title">Sign-in methods</h2></div>
        <div class="form-row">
          <div class="form-row__text">
            <p class="form-row__label">Passkeys</p>
            <p class="form-row__hint num">{{ user.passkeys }} on this account</p>
          </div>
          <div class="form-row__control">
            <RButton icon="i-jannchie-fingerprint" :loading="busy === 'passkey'" @click="addPasskey">Add a passkey</RButton>
          </div>
        </div>
        <div v-if="hasGitHub || user.github" class="form-row">
          <div class="form-row__text">
            <p class="form-row__label">GitHub</p>
            <p class="form-row__hint">{{ user.github ? "Linked" : "Not linked" }}</p>
          </div>
          <div v-if="!user.github" class="form-row__control">
            <RButton icon="i-jannchie-github" :loading="busy === 'github'" @click="run('github', () => github('/link-social', '/settings'))">Link GitHub</RButton>
          </div>
        </div>
      </section>

      <section class="section">
        <div class="section-head"><h2 class="section-title">Account</h2></div>
        <div class="form-row">
          <div class="form-row__text">
            <p class="form-row__label">Username</p>
            <p class="form-row__hint">@{{ user.handle }}</p>
          </div>
          <div class="form-row__control">
            <RButton icon="i-jannchie-logout" :loading="busy === 'signout'" @click="signOut">Sign out</RButton>
          </div>
        </div>
        <div class="form-row">
          <div class="form-row__text">
            <p class="form-row__label">Delete account</p>
            <p class="form-row__hint">Deletes the uploaded practice time and the public links.</p>
          </div>
          <div class="form-row__control">
            <RButton variant="danger" :loading="busy === 'delete'" @click="deleteAccount">Delete</RButton>
          </div>
        </div>
      </section>
      </div>
    </div>
  </div>
</template>

<style scoped>
.settings {
  max-width: 44rem;
}
</style>
