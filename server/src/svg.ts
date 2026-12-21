import { addDays, duration, lastDays, streak, total, type Stats } from "./stats.ts";

const escape = (s: string) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

/** Each badge's label, its number, and how its value says the number. */
export const METRICS = {
  today: { label: "Practice Time", amount: (s: Stats) => duration(lastDays(s, 1)), say: (a: string) => `${a} today` },
  week: { label: "Practice Time", amount: (s: Stats) => duration(lastDays(s, 7)), say: (a: string) => `${a}/wk` },
  month: { label: "Practice Time", amount: (s: Stats) => duration(lastDays(s, 30)), say: (a: string) => `${a}/mo` },
  total: { label: "Practice Time", amount: (s: Stats) => duration(total(s)), say: (a: string) => a },
  streak: { label: "Practice Streak", amount: (s: Stats) => String(streak(s)), say: (a: string) => `${a} ${a === "1" ? "day" : "days"}` },
} as const;

export type Metric = keyof typeof METRICS;

// A guitar pick, from @jannchie/iconify-json (fill-bold), white on the dark label
const PICK = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#fff" d="M5.25 14.84c-.49-1.09-.93-2.19-1.29-3.32-.16-.48-.28-.97-.4-1.46a10.69 10.69 0 01-.3-2.72A4.71 4.71 0 015 3.86 7.54 7.54 0 017.52 2.53a14.28 14.28 0 013.9-.62 16.13 16.13 0 014.37.42 8.5 8.5 0 012.75 1.18 4.95 4.95 0 011.92 2.4 5.22 5.22 0 01.28 2.14c-.03.38-.07.76-.13 1.13-.1.67-.27 1.32-.45 1.96a28.34 28.34 0 01-3.79 7.85c-.19.26-.38.52-.58.78a10.19 10.19 0 01-1.86 1.88 3.85 3.85 0 01-1.38.68 2.52 2.52 0 01-1.68-.2A5.65 5.65 0 019.38 21.07c-.24-.24-.48-.48-.7-.74-.52-.57-.98-1.21-1.4-1.85-.76-1.17-1.43-2.39-2.03-3.64z"/></svg>`;

/** Whether a colour given as 6 hex digits is light enough to need dark ink on it. */
function light(hex: string | null): boolean {
  if (!hex || !/^[0-9a-f]{6}$/i.test(hex)) return false;
  const [r, g, b] = [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.6;
}

/**
 * A shields.io endpoint document; the badge itself is drawn by a shields server. Dark label,
 * light value. `labelColor` is the one the embed asks shields for: the icon turns dark on a light one.
 */
export function shield(metric: Metric, stats: Stats, labelColor: string | null = null) {
  const icon = light(labelColor) ? PICK.replace('fill="#fff"', 'fill="#161618"') : PICK;
  return { schemaVersion: 1, label: METRICS[metric].label, message: METRICS[metric].say(METRICS[metric].amount(stats)), labelColor: "161618", color: "f4f4f5", logoSvg: icon, cacheSeconds: 300 };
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
