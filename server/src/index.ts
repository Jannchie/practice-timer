import { createAuth, HANDLE, handleTaken, type Env } from "./auth.ts";
import { loadStats } from "./stats.ts";
import { calendar, METRICS, shield, type Metric } from "./svg.ts";

const json = (data: unknown, status = 200) => Response.json(data, { status, headers: { "cache-control": "no-store" } });
const MAX_DAYS = 20_000;
const DAY = /^\d{4}-\d{2}-\d{2}$/;
const SHIELDS = "https://shields.jannchie.com";
const SHIELD_PARAMS = ["style", "label", "color", "label_color"];

async function sha256(text: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function randomToken(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  return btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** Forms and fetches from other sites must not act with the visitor's cookie. */
const sameOrigin = (request: Request, env: Env) => request.headers.get("origin") === new URL(env.BASE_URL).origin;

type UploadBody = { token?: string; utcOffset?: number; days?: [string, number][] };

/** The device an upload token belongs to. */
async function deviceOf(db: D1Database, body: UploadBody | null): Promise<string | null> {
  if (!body?.token) return null;
  return db.prepare(`SELECT id FROM upload_device WHERE tokenHash = ?`).bind(await sha256(body.token)).first<string>("id");
}

const chunks = <T>(items: T[], size: number) =>
  Array.from({ length: Math.ceil(items.length / size) }, (_, i) => items.slice(i * size, (i + 1) * size));

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const path = url.pathname;
    const db = env.DB;

    // ---------- Public images ----------
    // /u/<handle>/<metric>.svg is a badge: shields.jannchie.com draws it from
    // shield.json, and its look (style, label) is passed on to it
    const badge = path.match(/^\/u\/([a-z0-9-]+)\/([a-z]+)\.svg$/);
    if (badge && badge[2] in METRICS && request.method === "GET") {
      const data = new URL(`/u/${badge[1]}/shield.json?metric=${badge[2]}`, url.origin);
      const render = new URL("/endpoint", SHIELDS);
      for (const [key, value] of url.searchParams) if (SHIELD_PARAMS.includes(key)) render.searchParams.set(key, value);
      // The icon is drawn in the JSON, so it needs the label's colour to stay visible on it
      const labelColor = url.searchParams.get("label_color");
      if (labelColor) data.searchParams.set("label_color", labelColor);
      render.searchParams.set("url", data.href);
      return new Response(null, { status: 302, headers: { location: render.href, "cache-control": "public, max-age=300" } });
    }

    const image = path.match(/^\/u\/([a-z0-9-]+)\/(shield\.json|calendar\.svg)$/);
    if (image && request.method === "GET") {
      const [, handle, kind] = image;
      const stats = await loadStats(db, handle);
      if (!stats) return new Response("not found", { status: 404 });
      const cache = "public, max-age=300";
      if (kind === "shield.json") {
        const metric = (url.searchParams.get("metric") ?? "week") as Metric;
        if (!(metric in METRICS)) return json({ error: `metric is one of ${Object.keys(METRICS).join(", ")}` }, 400);
        return Response.json(shield(metric, stats, url.searchParams.get("label_color")), { headers: { "cache-control": cache } });
      }
      return new Response(calendar(stats, handle, url.searchParams.get("lang") ?? "en"), {
        headers: { "content-type": "image/svg+xml; charset=utf-8", "cache-control": cache },
      });
    }

    // Not needed for the images above
    const auth = createAuth(env);
    if (path.startsWith("/api/auth/")) return auth.handler(request);

    // ---------- Desktop app ----------
    if (path === "/api/devices" && request.method === "POST") {
      // Called with the session the device authorization flow handed out; it
      // is exchanged for an upload token and ended
      const signedIn = await auth.api.getSession({ headers: request.headers });
      if (!signedIn) return json({ error: "not signed in" }, 401);
      const { name } = await request.json<{ name?: string }>().catch(() => ({ name: undefined }));
      const token = randomToken();
      await db
        .prepare(`INSERT INTO upload_device (id, userId, name, tokenHash, createdAt) VALUES (?, ?, ?, ?, ?)`)
        .bind(crypto.randomUUID(), signedIn.user.id, (name ?? "Computer").slice(0, 60), await sha256(token), Date.now())
        .run();
      await auth.api.revokeSession({ body: { token: signedIn.session.token }, headers: request.headers });
      return json({ token });
    }

    if (path === "/api/devices/remove" && request.method === "POST") {
      const device = await deviceOf(db, await request.json<UploadBody>().catch(() => null));
      if (!device) return json({ error: "unknown device" }, 401);
      await db.prepare(`DELETE FROM upload_device WHERE id = ?`).bind(device).run();
      return json({ ok: true });
    }

    if (path === "/api/upload" && request.method === "POST") {
      const body = await request.json<UploadBody>().catch(() => null);
      const device = await deviceOf(db, body);
      if (!device) return json({ error: "unknown device" }, 401);
      const { days, utcOffset: offset } = body!;
      if (!Array.isArray(days) || days.length > MAX_DAYS || typeof offset !== "number" || Math.abs(offset) > 14 * 60) {
        return json({ error: "bad upload" }, 400);
      }
      if (!days.every((d) => Array.isArray(d) && DAY.test(d[0]) && typeof d[1] === "number" && d[1] >= 0 && d[1] <= 86_400)) {
        return json({ error: "bad day" }, 400);
      }
      // The whole history is sent, since the pause setting can change past
      // days; only the rows that differ are written
      const { results } = await db.prepare(`SELECT day, seconds FROM practice_day WHERE deviceId = ?`).bind(device).all<{ day: string; seconds: number }>();
      const stored = new Map(results.map((r) => [r.day, r.seconds]));
      const sent = new Set(days.map(([day]) => day));
      const changed = days.filter(([day, seconds]) => stored.get(day) !== seconds);
      const gone = [...stored.keys()].filter((day) => !sent.has(day));
      const statements = [
        db.prepare(`UPDATE upload_device SET utcOffset = ?, uploadedAt = ? WHERE id = ?`).bind(Math.round(offset), Date.now(), device),
      ];
      // D1 allows 100 bound values per statement
      for (const chunk of chunks(gone, 99)) {
        statements.push(
          db.prepare(`DELETE FROM practice_day WHERE deviceId = ? AND day IN (${chunk.map(() => "?").join(", ")})`).bind(device, ...chunk),
        );
      }
      for (const chunk of chunks(changed, 33)) {
        statements.push(
          db
            .prepare(
              `INSERT INTO practice_day (deviceId, day, seconds) VALUES ${chunk.map(() => "(?, ?, ?)").join(", ")}
               ON CONFLICT (deviceId, day) DO UPDATE SET seconds = excluded.seconds`,
            )
            .bind(...chunk.flatMap(([day, seconds]) => [device, day, seconds])),
        );
      }
      await db.batch(statements);
      return json({ ok: true });
    }

    // ---------- Web app (the pages themselves are static assets) ----------
    if (path.startsWith("/api/handle/")) {
      const handle = path.slice("/api/handle/".length);
      return json({ available: HANDLE.test(handle) && !(await handleTaken(db, handle)) });
    }

    const hasGitHub = !!(env.GITHUB_CLIENT_ID && env.GITHUB_CLIENT_SECRET);
    const current = await auth.api.getSession({ headers: request.headers });

    if (path === "/api/me" && request.method === "GET") {
      if (!current) return json({ hasGitHub, user: null });
      const userId = current.user.id;
      const handle = (current.user as { handle?: string }).handle ?? "";
      const [[devices, github, passkeys], stats] = await Promise.all([
        db.batch<Record<string, unknown>>([
        db.prepare(`SELECT id, name, uploadedAt FROM upload_device WHERE userId = ? ORDER BY createdAt`).bind(userId),
        db.prepare(`SELECT 1 FROM account WHERE userId = ? AND providerId = 'github'`).bind(userId),
        db.prepare(`SELECT COUNT(*) AS n FROM passkey WHERE userId = ?`).bind(userId),
        ]),
        loadStats(db, handle),
      ]);
      return json({
        hasGitHub,
        user: {
          handle,
          // The number each badge shows, for the overview; null before a computer is connected
          stats: stats && devices.results.length > 0 ? Object.fromEntries(Object.entries(METRICS).map(([key, m]) => [key, m.amount(stats)])) : null,
          devices: devices.results,
          github: github.results.length > 0,
          passkeys: passkeys.results[0]?.n ?? 0,
        },
      });
    }

    if (path === "/api/me/devices/remove" && request.method === "POST") {
      if (!current || !sameOrigin(request, env)) return json({ error: "forbidden" }, 403);
      const { id } = await request.json<{ id?: string }>().catch(() => ({ id: undefined }));
      await db.prepare(`DELETE FROM upload_device WHERE id = ? AND userId = ?`).bind(String(id), current.user.id).run();
      return json({ ok: true });
    }

    return new Response("not found", { status: 404 });
  },
} satisfies ExportedHandler<Env>;

