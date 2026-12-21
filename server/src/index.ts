import { createAuth, HANDLE, handleTaken, type Env } from "./auth.ts";
import { escape, page, SIGN_IN_SCRIPT, signInForm } from "./pages.ts";
import { loadStats } from "./stats.ts";
import { calendar, METRICS, shield, type Metric } from "./svg.ts";

const json = (data: unknown, status = 200) => Response.json(data, { status, headers: { "cache-control": "no-store" } });
const MAX_DAYS = 20_000;
/** Draws the badges from this server's endpoint JSON */
const SHIELDS = "https://shields.jannchie.com";
const DAY = /^\d{4}-\d{2}-\d{2}$/;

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
    const image = path.match(/^\/u\/([a-z0-9-]+)\/(shield\.json|calendar\.svg)$/);
    if (image && request.method === "GET") {
      const [, handle, kind] = image;
      const stats = await loadStats(db, handle);
      if (!stats) return new Response("not found", { status: 404 });
      const cache = "public, max-age=300";
      if (kind === "shield.json") {
        const metric = (url.searchParams.get("metric") ?? "week") as Metric;
        if (!(metric in METRICS)) return json({ error: `metric is one of ${Object.keys(METRICS).join(", ")}` }, 400);
        return Response.json(shield(metric, stats), { headers: { "cache-control": cache } });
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

    // ---------- Website ----------
    if (path.startsWith("/api/handle/")) {
      const handle = path.slice("/api/handle/".length);
      return json({ available: HANDLE.test(handle) && !(await handleTaken(db, handle)) });
    }

    const hasGitHub = !!(env.GITHUB_CLIENT_ID && env.GITHUB_CLIENT_SECRET);
    const current = await auth.api.getSession({ headers: request.headers });

    if (path === "/me/devices/remove" && request.method === "POST") {
      if (!current || !sameOrigin(request, env)) return new Response("forbidden", { status: 403 });
      const form = await request.formData();
      await db.prepare(`DELETE FROM upload_device WHERE id = ? AND userId = ?`).bind(String(form.get("id")), current.user.id).run();
      return Response.redirect(`${env.BASE_URL}/me`, 303);
    }

    if (path === "/device") {
      const code = (url.searchParams.get("user_code") ?? "").toUpperCase();
      if (!current) {
        return page("Connect the app", `<h1>Connect the practice timer</h1><p class="muted">Sign in to let this computer upload its practice totals.</p>${signInForm(hasGitHub)}`, SIGN_IN_SCRIPT);
      }
      // Claims the code for this account, which approving it requires
      const verified = await auth.api.deviceVerify({ query: { user_code: code }, headers: request.headers }).catch(() => null);
      if (verified?.status !== "pending") {
        return page("Connect the app", `<h1>Connect the practice timer</h1><p>This code is not valid any more. Start again from the app.</p>`);
      }
      const handle = (current.user as { handle?: string }).handle ?? "";
      return page(
        "Connect the app",
        `<h1>Connect the practice timer</h1>
<p>Allow the computer showing the code <code>${escape(code)}</code> to upload practice totals to <b>@${escape(handle)}</b>?</p>
<p class="muted">It uploads time per day only. You can remove it later on your page.</p>
<div class="row"><button class="primary" id="allow">Allow</button><button id="deny">Deny</button></div><p class="error" id="error"></p>`,
        `const code = ${JSON.stringify(code)};
$("allow").onclick = run(async () => {
  await api("/device/approve", { userCode: code }); document.body.innerHTML = "<h1>Connected</h1><p>You can close this page and return to the app.</p>"; });
$("deny").onclick = run(async () => {
  await api("/device/deny", { userCode: code }); document.body.innerHTML = "<h1>Denied</h1><p>You can close this page.</p>"; });`,
      );
    }

    if (path === "/me") {
      if (!current) return Response.redirect(`${env.BASE_URL}/`, 302);
      const user = current.user as typeof current.user & { handle: string };
      const base = `${env.BASE_URL}/u/${user.handle}`;
      const [{ results: devices }, accounts, passkeys] = await Promise.all([
        db.prepare(`SELECT id, name, uploadedAt FROM upload_device WHERE userId = ? ORDER BY createdAt`).bind(user.id).all<{ id: string; name: string; uploadedAt: number | null }>(),
        db.prepare(`SELECT providerId FROM account WHERE userId = ?`).bind(user.id).all<{ providerId: string }>(),
        db.prepare(`SELECT COUNT(*) AS n FROM passkey WHERE userId = ?`).bind(user.id).first<number>("n"),
      ]);
      const linkedGitHub = accounts.results.some((a) => a.providerId === "github");
      const embeds = [
        ["Calendar", `${base}/calendar.svg`],
        ...(["week", "total", "streak"] as const).map((m) => [
          `Badge: ${METRICS[m].label}`,
          `${SHIELDS}/endpoint?url=${encodeURIComponent(`${base}/shield.json?metric=${m}`)}`,
        ]),
      ]
        .map(([name, src]) => `<p><b>${name}</b></p><img src="${escape(src)}" alt="${name}"><pre>![${name}](${escape(src)})</pre>`)
        .join("");
      const deviceRows = devices.length
        ? `<table>${devices
            .map(
              (d) => `<tr><td>${escape(d.name)} <span class="muted">· ${d.uploadedAt ? `last upload ${new Date(d.uploadedAt).toISOString().slice(0, 10)}` : "no upload yet"}</span></td>
<td><form method="post" action="/me/devices/remove"><input type="hidden" name="id" value="${escape(d.id)}"><button class="danger">Remove</button></form></td></tr>`,
            )
            .join("")}</table>`
        : `<p class="muted">None yet. In the practice timer's tray menu, choose "Share statistics…".</p>`;
      return page(
        `@${user.handle}`,
        `<h1>@${escape(user.handle)}</h1>
<p class="muted">Paste these into a README, such as your GitHub profile. Badges are drawn by <a href="${SHIELDS}/docs">${SHIELDS.slice(8)}</a>, so its options work, such as <code>&amp;style=for-the-badge</code>; <code>metric</code> is today, week, month, total or streak.</p>
${embeds}
<h2>Computers</h2>${deviceRows}
<h2>Sign-in methods</h2>
<div class="row"><span>${passkeys ?? 0} passkey${passkeys === 1 ? "" : "s"}</span><button id="addkey">Add a passkey</button></div>
${hasGitHub ? `<p class="row" style="margin-top:12px">${linkedGitHub ? "GitHub is linked." : `<button id="link">Link GitHub</button>`}</p>` : ""}
<p class="error" id="error"></p>
<h2>Account</h2>
<div class="row"><button id="signout">Sign out</button><button class="danger" id="delete">Delete account and data</button></div>`,
        `$("addkey").onclick = run(async () => { await createPasskey(); location.reload(); });
$("link") && ($("link").onclick = run(() => github("/link-social")));
$("signout").onclick = run(async () => { await api("/sign-out", {}); location.href = "/"; });
$("delete").onclick = run(async () => {
  if (!confirm("Delete your account and all uploaded practice data? This cannot be undone.")) return;
  await api("/delete-user", {}); location.href = "/";
});`,
      );
    }

    if (path === "/") {
      if (current) return Response.redirect(`${env.BASE_URL}/me`, 302);
      return page(
        "Practice",
        `<h1>Practice</h1>
<p>Share the practice time recorded by <a href="https://github.com/Jannchie/practice-timer">practice-timer</a> as badges and a calendar you can embed in a README.</p>
${signInForm(hasGitHub)}`,
        SIGN_IN_SCRIPT,
      );
    }

    return new Response("not found", { status: 404 });
  },
} satisfies ExportedHandler<Env>;

