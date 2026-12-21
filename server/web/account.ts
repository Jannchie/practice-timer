// Who is signed in, and Better Auth's endpoints, called directly: WebAuthn JSON is converted by the browser
import { ref } from "vue";

export const METRICS = ["today", "week", "month", "total", "streak"] as const;
export type Metric = (typeof METRICS)[number];
export const METRIC_NAMES: Record<Metric, string> = {
  today: "Today",
  week: "This week",
  month: "Last 30 days",
  total: "Total",
  streak: "Streak",
};

export interface Device {
  id: string;
  name: string;
  uploadedAt: number | null;
}

export interface User {
  handle: string;
  devices: Device[];
  github: boolean;
  passkeys: number;
  /** Each badge's number; null before the first upload */
  stats: Record<Metric, string> | null;
}

export const me = ref<User | null>(null);
export const hasGitHub = ref(false);

let loaded: Promise<void> | null = null;

export function refresh(): Promise<void> {
  loaded = fetch("/api/me")
    .then((r) => r.json())
    .then((data: { hasGitHub: boolean; user: User | null }) => {
      me.value = data.user;
      hasGitHub.value = data.hasGitHub;
    });
  return loaded;
}

/** The first load; later calls wait for it instead of asking again. */
export const ensureLoaded = () => loaded ?? refresh();

export async function api<T = any>(path: string, body?: unknown): Promise<T> {
  const response = await fetch(`/api/auth${path}`, {
    method: body === undefined ? "GET" : "POST",
    headers: { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = await response.json().catch(() => null);
  if (!response.ok) throw new Error(data?.message || data?.error_description || data?.code || response.statusText);
  return data;
}

/** With a handle: creates the account and signs in. Without: adds a passkey to the signed-in account. */
export async function createPasskey(handle?: string) {
  const query = handle ? `?context=${encodeURIComponent(handle)}` : "";
  const options = await api(`/passkey/generate-register-options${query}`);
  const credential = (await navigator.credentials.create({
    publicKey: PublicKeyCredential.parseCreationOptionsFromJSON(options),
  })) as PublicKeyCredential;
  await api("/passkey/verify-registration", { response: credential.toJSON(), createSession: !!handle });
}

export async function signInWithPasskey() {
  const options = await api("/passkey/generate-authenticate-options");
  const credential = (await navigator.credentials.get({
    publicKey: PublicKeyCredential.parseRequestOptionsFromJSON(options),
  })) as PublicKeyCredential;
  await api("/passkey/verify-authentication", { response: credential.toJSON() });
}

/** Leaves for GitHub, which sends the browser back to `back`. */
export async function github(path: "/sign-in/social" | "/link-social", back: string) {
  const { url } = await api<{ url: string }>(path, { provider: "github", callbackURL: back });
  location.href = url;
}

export function message(error: unknown): string {
  if (error instanceof Error && error.name === "NotAllowedError") return "Cancelled.";
  return error instanceof Error ? error.message : String(error);
}
