import { escape } from "./pages.ts";
import { addDays, duration, lastDays, streak, total, type Stats } from "./stats.ts";

export const METRICS = {
  today: { label: "today", value: (s: Stats) => duration(lastDays(s, 1)) },
  week: { label: "this week", value: (s: Stats) => duration(lastDays(s, 7)) },
  month: { label: "last 30 days", value: (s: Stats) => duration(lastDays(s, 30)) },
  total: { label: "total", value: (s: Stats) => duration(total(s)) },
  streak: { label: "streak", value: (s: Stats) => `${streak(s)} ${streak(s) === 1 ? "day" : "days"}` },
} as const;

export type Metric = keyof typeof METRICS;

/** A shields.io endpoint document; the badge itself is drawn by a shields server. */
export function shield(metric: Metric, stats: Stats) {
  return { schemaVersion: 1, label: `practice ${METRICS[metric].label}`, message: METRICS[metric].value(stats), color: "e76624" };
}

const LEVELS = [1800, 3600, 7200];
const level = (s: number) => (s > 0 ? 1 + LEVELS.filter((min) => s >= min).length : 0);

/** 53 weeks of practice, Monday first, like GitHub's contribution graph. */
export function calendar(stats: Stats, handle: string, locale: string): string {
  const [cell, gap, left, top] = [10, 3, 30, 34];
  const step = cell + gap;
  const weekday = (Date.parse(stats.today) / 86_400_000 + 3) % 7; // Monday = 0
  const last = 52 * 7 + weekday;
  const width = left + 53 * step;
  const height = top + 7 * step + 4;
  const month = new Intl.DateTimeFormat(locale, { month: "short", timeZone: "UTC" });
  const week = new Intl.DateTimeFormat(locale, { weekday: "short", timeZone: "UTC" });
  const year = lastDays(stats, last + 1);

  let marks = "";
  for (let i = 0; i <= last; i++) {
    const day = addDays(stats.today, i - last);
    const x = left + Math.floor(i / 7) * step;
    if (day.endsWith("-01") && i / 7 < 52) {
      marks += `<text x="${x}" y="${top - 6}" class="t">${escape(month.format(Date.parse(day)))}</text>`;
    }
    const s = stats.days.get(day) ?? 0;
    marks += `<rect x="${x}" y="${top + (i % 7) * step}" width="${cell}" height="${cell}" rx="2" class="l${level(s)}"><title>${day}: ${s ? duration(s) : "-"}</title></rect>`;
  }
  for (const row of [0, 2, 4]) {
    const day = Date.parse(addDays(stats.today, row - weekday));
    marks += `<text x="0" y="${top + row * step + 9}" class="t">${escape(week.format(day))}</text>`;
  }
  const title = `@${handle} · ${duration(year)} in the past year`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" role="img" aria-label="${escape(title)}">
<style>
text { font: 10px -apple-system, "Segoe UI", Helvetica, Arial, sans-serif; fill: #59636e }
.h { font-size: 12px; font-weight: 600; fill: #1f2328 }
.l0 { fill: #eff2f5 } .l1 { fill: #f79f70 } .l2 { fill: #ea7235 } .l3 { fill: #c44d14 } .l4 { fill: #7c2d06 }
@media (prefers-color-scheme: dark) {
  text { fill: #9198a1 } .h { fill: #f0f6fc }
  .l0 { fill: #151b23 } .l1 { fill: #803b11 } .l2 { fill: #b04d18 } .l3 { fill: #e76624 } .l4 { fill: #ffac80 }
}
</style>
<text x="0" y="12" class="h">${escape(title)}</text>
${marks}
</svg>`;
}
