<script setup lang="ts">
// The practice timer's sign-in: the app opens this page with the code it shows, and the
// signed-in person allows or denies it
import { onMounted, ref } from "vue";
import { useRoute } from "vue-router";
import { api, me, message } from "../account.ts";

const route = useRoute();
const code = String(route.query.user_code ?? "").toUpperCase();
const state = ref<"checking" | "pending" | "invalid" | "approved" | "denied">("checking");
const busy = ref(false);
const error = ref("");

// Opening the code while signed in claims it for this account, which approving requires
onMounted(async () => {
  const result = await api<{ status: string }>(`/device?user_code=${encodeURIComponent(code)}`).catch(() => null);
  state.value = result?.status === "pending" ? "pending" : "invalid";
});

async function answer(action: "approve" | "deny") {
  busy.value = true;
  error.value = "";
  try {
    await api(`/device/${action}`, { userCode: code });
    state.value = action === "approve" ? "approved" : "denied";
  } catch (e) {
    error.value = message(e);
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <div class="bare">
    <main class="panel bare__card">
      <span class="bare__brand">
        <span class="bare__mark"><span class="i-jannchie-monitor" aria-hidden="true" /></span>
        <span>Connect the practice timer</span>
      </span>

      <span v-if="state === 'checking'" class="spinner" aria-label="Loading" />

      <div v-else-if="state === 'pending'" class="bare__form">
        <h1 class="page-title whitespace-normal">Allow this computer to upload practice time to @{{ me?.handle }}?</h1>
        <code class="device-code">{{ code }}</code>
        <p class="field__hint">Check that the app shows the same code. It uploads the time practised per day, nothing else.</p>
        <div class="flex gap-2">
          <button id="allow" type="button" class="btn btn--primary flex-1 bare__submit" :disabled="busy" @click="answer('approve')">Allow</button>
          <button id="deny" type="button" class="btn flex-1 bare__submit" :disabled="busy" @click="answer('deny')">Deny</button>
        </div>
      </div>

      <p v-else class="page-title whitespace-normal" role="status">
        {{
          state === "approved"
            ? "Connected. You can close this page."
            : state === "denied"
              ? "Denied. You can close this page."
              : "This code is not valid any more. Start again from the app."
        }}
      </p>

      <p v-if="error" class="field__hint field__hint--danger" role="alert">{{ error }}</p>
    </main>
  </div>
</template>

<style scoped>
.device-code {
  font-family: var(--font-mono);
  font-size: 1.5rem;
  letter-spacing: 0.15em;
  text-align: center;
  padding: 0.5rem;
  border-radius: var(--radius-md);
  background: var(--fill);
}
</style>
