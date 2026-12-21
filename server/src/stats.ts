export interface Stats {
  today: string;
  days: Map<string, number>;
}

const DAY_MS = 86_400_000;

export const addDays = (day: string, n: number) => new Date(Date.parse(day) + n * DAY_MS).toISOString().slice(0, 10);

/** The user's current local date, from the UTC offset their computer reported. */
function localToday(utcOffsetMinutes: number): string {
  return new Date(Date.now() + utcOffsetMinutes * 60_000).toISOString().slice(0, 10);
}

export async function loadStats(db: D1Database, handle: string): Promise<Stats | null> {
  // One round trip: these images are the most requested paths
  const userId = `(SELECT id FROM user WHERE handle = ?)`;
  const [user, offset, days] = await db.batch<Record<string, unknown>>([
    db.prepare(`SELECT 1 FROM user WHERE handle = ?`).bind(handle),
    db.prepare(`SELECT utcOffset FROM upload_device WHERE userId = ${userId} ORDER BY uploadedAt DESC LIMIT 1`).bind(handle),
    db
      .prepare(
        `SELECT day, SUM(seconds) AS seconds FROM practice_day
         JOIN upload_device ON upload_device.id = practice_day.deviceId
         WHERE upload_device.userId = ${userId} GROUP BY day`,
      )
      .bind(handle),
  ]);
  if (!user.results.length) return null;
  const rows = days.results as { day: string; seconds: number }[];
  return {
    today: localToday((offset.results[0]?.utcOffset as number | undefined) ?? 0),
    days: new Map(rows.map((r) => [r.day, r.seconds])),
  };
}

export function total({ days }: Stats): number {
  let sum = 0;
  for (const s of days.values()) sum += s;
  return sum;
}

/** Seconds in the `n` days ending today. */
export function lastDays({ days, today }: Stats, n: number): number {
  let sum = 0;
  for (let i = 0; i < n; i++) sum += days.get(addDays(today, -i)) ?? 0;
  return sum;
}

/** Consecutive days with practice; not broken until today is over. */
export function streak({ days, today }: Stats): number {
  let day = days.get(today) ? today : addDays(today, -1);
  let n = 0;
  while ((days.get(day) ?? 0) > 0) {
    n++;
    day = addDays(day, -1);
  }
  return n;
}

export function duration(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  const h = Math.floor(minutes / 60);
  if (h >= 100) return `${h}h`;
  if (h === 0) return `${minutes}m`;
  return `${h}h ${String(minutes % 60).padStart(2, "0")}m`;
}
