<script setup lang="ts">
// Make a badge or the calendar: choose what it shows and how it looks, see it, copy the code.
// The preview loads the public address, so what shows here is what others see.
import { RColorField, RSegmented, RSelect } from "@roku-ui/vue";
import { computed, ref } from "vue";
import { me, METRIC_NAMES, METRICS, type Metric } from "../account.ts";
import CopyField from "../components/CopyField.vue";

const STYLES = ["flat", "flat-square", "plastic", "for-the-badge", "social"] as const;
const LANGS = [
  { value: "en", label: "English" },
  { value: "zh-CN", label: "简体中文" },
  { value: "ja", label: "日本語" },
];

const kind = ref<"badge" | "calendar">("badge");
const metric = ref<Metric>("week");
const style = ref<(typeof STYLES)[number]>("flat");
const label = ref("");
// Empty: the badge's own colours, a dark label and a light value
const labelColor = ref("");
const valueColor = ref("");
const lang = ref("en");
// The address that did not draw: shields.jannchie.com cannot reach a local server
const failed = ref("");

/** Parameters equal to the default stay out of the address. */
function query(pairs: [string, string, string][]): string {
  const q = new URLSearchParams();
  for (const [key, value, fallback] of pairs) if (value && value !== fallback) q.set(key, value);
  const s = q.toString();
  return s ? `?${s}` : "";
}

// The label the server gives each badge, shown until another is typed
const defaultLabel = computed(() => (metric.value === "streak" ? "Practice Streak" : "Practice Time"));

const base = computed(() => `${location.origin}/u/${me.value!.handle}`);
const url = computed(() =>
  kind.value === "badge"
    ? `${base.value}/${metric.value}.svg${query([
        ["style", style.value, "flat"],
        ["label", label.value, ""],
        ["label_color", labelColor.value.replace("#", ""), ""],
        ["color", valueColor.value.replace("#", ""), ""],
      ])}`
    : `${base.value}/calendar.svg${query([["lang", lang.value, "en"]])}`,
);
const alt = computed(() => (kind.value === "badge" ? `${label.value || defaultLabel.value}: ${METRIC_NAMES[metric.value]}` : "Practice calendar"));
const link = "https://github.com/Jannchie/practice-timer";

const markdown = computed(() => `[![${alt.value}](${url.value})](${link})`);
const esc = (s: string) => s.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");
const html = computed(() => `<a href="${link}"><img src="${esc(url.value)}" alt="${esc(alt.value)}"></a>`);
</script>

<template>
  <div class="page">
    <header class="page-header">
      <div class="page-header__title">
        <h1 class="page-title">Badges</h1>
      </div>
    </header>

    <div class="page-body embeds">
      <section class="panel embeds__form" aria-label="Options">
        <div class="field">
          <span class="field__label">Kind</span>
          <RSegmented
            v-model="kind"
            wide
            label="Kind"
            :options="[
              { value: 'badge', label: 'Badge' },
              { value: 'calendar', label: 'Calendar' },
            ]"
          />
        </div>

        <template v-if="kind === 'badge'">
          <div class="field">
            <span class="field__label">Shows</span>
            <RSelect v-model="metric" wide label="Shows" :options="METRICS.map((m) => ({ value: m, label: METRIC_NAMES[m] }))" />
          </div>
          <div class="field">
            <span class="field__label">Style</span>
            <RSelect v-model="style" wide label="Style" :options="STYLES.map((s) => ({ value: s, label: s }))" />
          </div>
          <label class="field">
            <span class="field__label">Label</span>
            <input v-model.trim="label" class="input" :placeholder="defaultLabel" maxlength="40" spellcheck="false">
          </label>
          <div class="colors">
            <div class="field">
              <span class="field__label">Label colour</span>
              <RColorField v-model="labelColor" label="Label colour" placeholder="#161618" />
            </div>
            <div class="field">
              <span class="field__label">Value colour</span>
              <RColorField v-model="valueColor" label="Value colour" placeholder="#f4f4f5" />
            </div>
          </div>
        </template>

        <div v-else class="field">
          <span class="field__label">Month names</span>
          <RSelect v-model="lang" wide label="Month names" :options="LANGS" />
        </div>
      </section>

      <div class="embeds__out">
        <section class="panel embeds__preview" aria-label="Preview">
          <p v-if="failed === url" class="embeds__failed">The badge server could not load this address.</p>
          <img v-else :key="url" :src="url" :alt="alt" @error="failed = url">
        </section>

        <CopyField label="Markdown" :value="markdown" />
        <CopyField label="HTML" :value="html" />
        <CopyField label="Address" :value="url" />
      </div>
    </div>
  </div>
</template>

<style scoped>
.embeds {
  display: grid;
  gap: 1rem;
  align-items: start;
}

@media (min-width: 1024px) {
  .embeds {
    grid-template-columns: 17rem minmax(0, 1fr);
  }
}

.embeds__form {
  display: grid;
  gap: 0.875rem;
  padding: 1rem;
}

.colors {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 0.75rem;
}

.embeds__out {
  display: grid;
  gap: 0.875rem;
  min-width: 0;
}

/* The picture at its own size in the middle of a panel; shrunk to fit, as a README shrinks it */
.embeds__preview {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 9rem;
  padding: 1.5rem 1rem;
}

.embeds__preview > img {
  max-width: 100%;
  height: auto;
}

.embeds__failed {
  margin: 0;
  font-size: 0.8125rem;
  color: var(--text-3);
}
</style>
