<script setup lang="ts">
// Sign in or create an account; a card of its own, outside the shell
import { RSegmented } from "@roku-ui/vue";
import { ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { HANDLE } from "../../src/handle.ts";
import { createPasskey, github, hasGitHub, message, refresh, signInWithPasskey } from "../account.ts";
import { safeNext } from "../router.ts";

const route = useRoute();
const router = useRouter();

const mode = ref<"signIn" | "create">("signIn");
const handle = ref("");
const busy = ref(false);
const error = ref("");

async function run(step: () => Promise<void>) {
  busy.value = true;
  error.value = "";
  try {
    await step();
    await refresh();
    await router.replace(safeNext(route.query.next));
  } catch (e) {
    error.value = message(e);
  } finally {
    busy.value = false;
  }
}

const create = () =>
  run(async () => {
    const wanted = handle.value.trim().toLowerCase();
    if (!HANDLE.test(wanted)) throw new Error("Use lowercase letters, digits and hyphens.");
    const { available } = await fetch(`/api/handle/${wanted}`).then((r) => r.json());
    if (!available) throw new Error("That username is taken.");
    await createPasskey(wanted);
  });

function signInWithGitHub() {
  busy.value = true;
  github("/sign-in/social", safeNext(route.query.next)).catch((e) => {
    error.value = message(e);
    busy.value = false;
  });
}
</script>

<template>
  <div class="bare">
    <main class="panel bare__card">
      <span class="bare__brand">
        <span class="bare__mark"><span class="i-jannchie-guitar-pick" aria-hidden="true" /></span>
        <span>Practice</span>
      </span>

      <p class="text-sm text-text-2">
        Badges and a calendar of the time you practise, from
        <a class="text-link" href="https://github.com/Jannchie/practice-timer">practice-timer</a>.
      </p>

      <div class="bare__form">
        <RSegmented
          v-model="mode"
          wide
          label="Sign in or create an account"
          :options="[
            { value: 'signIn', label: 'Sign in' },
            { value: 'create', label: 'Create account' },
          ]"
        />

        <button v-if="mode === 'signIn'" type="button" class="btn btn--primary btn--wide bare__submit" :disabled="busy" @click="run(signInWithPasskey)">
          <span class="i-jannchie-fingerprint" aria-hidden="true" />Sign in with a passkey
        </button>

        <form v-else class="bare__form" @submit.prevent="create">
          <label class="field">
            <span class="field__label">Username</span>
            <input v-model.trim="handle" class="input input--lg" autocomplete="username webauthn" autocapitalize="none" spellcheck="false" placeholder="your-name" required>
            <span class="field__hint">Appears in your public links, such as /u/your-name/calendar.svg</span>
          </label>
          <button type="submit" class="btn btn--primary btn--wide bare__submit" :disabled="busy">
            <span class="i-jannchie-fingerprint" aria-hidden="true" />Create with a passkey
          </button>
        </form>
      </div>

      <button v-if="hasGitHub" type="button" class="btn btn--wide bare__submit" :disabled="busy" @click="signInWithGitHub">
        <span class="i-jannchie-github" aria-hidden="true" />Continue with GitHub
      </button>

      <p v-if="error" class="field__hint field__hint--danger" role="alert">{{ error }}</p>
    </main>
  </div>
</template>
