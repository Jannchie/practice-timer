import { HANDLE } from "./auth.ts";

export const escape = (s: string) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

const STYLE = `
:root { color-scheme: light dark; --ink: #1f2328; --ink-2: #59636e; --line: #d1d9e0; --accent: #d9581b; --surface: #fff; }
@media (prefers-color-scheme: dark) { :root { --ink: #f0f6fc; --ink-2: #9198a1; --line: #3d444d; --accent: #f0732f; --surface: #0d1117; } }
* { box-sizing: border-box; }
body { max-width: 720px; margin: 0 auto; padding: 48px 24px; background: var(--surface); color: var(--ink);
  font: 15px/1.6 -apple-system, "Segoe UI", "Hiragino Sans", "Microsoft YaHei UI", sans-serif; }
h1 { font-size: 24px; margin: 0 0 4px; } h2 { font-size: 16px; margin: 40px 0 12px; }
p { margin: 0 0 12px; } .muted { color: var(--ink-2); }
a { color: var(--accent); }
button { font: inherit; padding: 7px 14px; border-radius: 6px; border: 1px solid var(--line); background: transparent; color: var(--ink); cursor: pointer; text-decoration: none; display: inline-block; }
button.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
button.danger { color: #d1242f; }
input { font: inherit; padding: 7px 10px; border-radius: 6px; border: 1px solid var(--line); background: transparent; color: var(--ink); width: 220px; }
.row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
.error { color: #d1242f; min-height: 1.6em; }
code, pre { font-family: ui-monospace, "Cascadia Mono", Consolas, monospace; font-size: 13px; }
pre { padding: 10px 12px; border: 1px solid var(--line); border-radius: 6px; overflow-x: auto; margin: 6px 0 16px; white-space: pre-wrap; word-break: break-all; }
table { border-collapse: collapse; width: 100%; font-variant-numeric: tabular-nums; }
td { padding: 6px 0; border-bottom: 1px solid var(--line); } td:last-child { text-align: right; }
img { max-width: 100%; }
`;

/** Calls Better Auth's endpoints; WebAuthn JSON is converted by the browser. */
const SCRIPT = `
const $ = (id) => document.getElementById(id);
const say = (text) => { $("error").textContent = text; };
async function api(path, body) {
  const r = await fetch("/api/auth" + path, { method: body === undefined ? "GET" : "POST", headers: { "content-type": "application/json" }, body: body === undefined ? undefined : JSON.stringify(body) });
  const data = await r.json().catch(() => null);
  if (!r.ok) throw new Error(data?.message || data?.code || r.statusText);
  return data;
}
async function createPasskey(context) {
  const options = await api("/passkey/generate-register-options" + (context ? "?context=" + encodeURIComponent(context) : ""));
  const credential = await navigator.credentials.create({ publicKey: PublicKeyCredential.parseCreationOptionsFromJSON(options) });
  return api("/passkey/verify-registration", { response: credential.toJSON(), createSession: !!context });
}
async function signInWithPasskey() {
  const options = await api("/passkey/generate-authenticate-options");
  const credential = await navigator.credentials.get({ publicKey: PublicKeyCredential.parseRequestOptionsFromJSON(options) });
  await api("/passkey/verify-authentication", { response: credential.toJSON() });
}
async function github(path) {
  const { url } = await api(path, { provider: "github", callbackURL: location.pathname + location.search });
  location.href = url;
}
function run(fn) {
  return async (...args) => {
    say("");
    try { await fn(...args); } catch (e) { say(e.name === "NotAllowedError" ? "Cancelled." : e.message); }
  };
}
`;

export function page(title: string, body: string, script = ""): Response {
  const html = `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escape(title)}</title><style>${STYLE}</style></head><body>${body}
<script>${SCRIPT}${script}</script></body></html>`;
  return new Response(html, { headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" } });
}

/** Sign-in and sign-up; reloads the page once signed in. */
export function signInForm(hasGitHub: boolean): string {
  return `
<h2>Sign in</h2>
<div class="row"><button class="primary" id="signin">Sign in with a passkey</button>
${hasGitHub ? `<button id="gh">Sign in with GitHub</button>` : ""}</div>
<h2>Create an account</h2>
<p class="muted">The username appears in your public links, for example <code>/u/username/calendar.svg</code>.</p>
<div class="row"><input id="handle" placeholder="username" autocomplete="username webauthn" spellcheck="false">
<button id="signup">Create with a passkey</button></div>
<p class="error" id="error"></p>`;
}

export const SIGN_IN_SCRIPT = `
$("signin").onclick = run(async () => { await signInWithPasskey(); location.reload(); });
$("gh") && ($("gh").onclick = run(() => github("/sign-in/social")));
$("signup").onclick = run(async () => {
  const handle = $("handle").value.trim().toLowerCase();
  if (!${HANDLE}.test(handle)) throw new Error("Use letters, digits and hyphens.");
  const check = await fetch("/api/handle/" + handle).then((r) => r.json());
  if (!check.available) throw new Error("That username is taken.");
  await createPasskey(handle);
  location.reload();
});
`;
