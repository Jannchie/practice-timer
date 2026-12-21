import { passkey } from "@better-auth/passkey";
import { betterAuth, type BetterAuthOptions } from "better-auth";
import { bearer, deviceAuthorization } from "better-auth/plugins";

export interface Env {
  DB: D1Database;
  BASE_URL: string;
  BETTER_AUTH_SECRET: string;
  GITHUB_CLIENT_ID?: string;
  GITHUB_CLIENT_SECRET?: string;
}

/** The desktop app's client id in the device authorization flow. */
const DESKTOP_CLIENT = "practice-timer";

/** Lowercase letters, digits and inner hyphens, as on GitHub. */
export const HANDLE = /^[a-z0-9](?:[a-z0-9-]{0,37}[a-z0-9])?$/;

export async function handleTaken(db: D1Database, handle: string): Promise<boolean> {
  return (await db.prepare("SELECT 1 FROM user WHERE handle = ?").bind(handle).first()) !== null;
}

/** `wanted`, or with a number appended until it is free. */
async function freeHandle(db: D1Database, wanted: string): Promise<string> {
  const base = wanted.toLowerCase().replace(/[^a-z0-9-]/g, "").replace(/^-+|-+$/g, "").slice(0, 30) || "user";
  for (let n = 1; ; n++) {
    const handle = n === 1 ? base : `${base}-${n}`;
    if (!(await handleTaken(db, handle))) return handle;
  }
}

/** The options without the database, so the schema can be generated from them. */
export function authOptions(env: Omit<Env, "DB">, db: D1Database) {
  return {
    baseURL: env.BASE_URL,
    secret: env.BETTER_AUTH_SECRET,
    user: {
      additionalFields: {
        // The name in public addresses, /u/<handle>/…
        handle: { type: "string", required: true, unique: true, input: false },
      },
      deleteUser: { enabled: true },
    },
    account: {
      // Passkey accounts have no real email, so GitHub is linked regardless
      accountLinking: { enabled: true, allowDifferentEmails: true, trustedProviders: [] },
    },
    socialProviders:
      env.GITHUB_CLIENT_ID && env.GITHUB_CLIENT_SECRET
        ? {
            github: {
              clientId: env.GITHUB_CLIENT_ID,
              clientSecret: env.GITHUB_CLIENT_SECRET,
              mapProfileToUser: (profile) => ({ handle: profile.login }),
            },
          }
        : {},
    databaseHooks: {
      user: {
        create: {
          before: async (user) => {
            const wanted = (user as { handle?: string }).handle ?? user.name;
            return { data: { ...user, handle: await freeHandle(db, wanted) } };
          },
        },
      },
    },
    rateLimit: { enabled: true, storage: "database" },
    advanced: { ipAddress: { ipAddressHeaders: ["cf-connecting-ip"] } },
    plugins: [
      // The desktop app signs in with the session token the device flow returns
      bearer(),
      passkey({
        rpID: new URL(env.BASE_URL).hostname,
        rpName: "Practice",
        registration: {
          // Signing up is creating a passkey: the account is created once it is verified
          requireSession: false,
          resolveUser: async ({ context }) => {
            const handle = (context ?? "").toLowerCase();
            if (!HANDLE.test(handle) || (await handleTaken(db, handle))) {
              throw new Error("handle not available");
            }
            return { id: crypto.randomUUID(), name: handle, displayName: handle };
          },
          afterVerification: async ({ ctx, user, context }) => {
            // Without a sign-up context, a signed-in user is adding another passkey
            if (!context) return;
            if (await handleTaken(db, user.name)) throw new Error("handle not available");
            const created = await ctx.context.internalAdapter.createUser({
              name: user.name,
              email: `${user.id}@users.practice.invalid`,
              emailVerified: false,
              handle: user.name,
            }, { method: "passkey" });
            return { userId: created.id };
          },
        },
      }),
      deviceAuthorization({
        verificationUri: "/device",
        expiresIn: "10m",
        interval: "5s",
        validateClient: (id) => id === DESKTOP_CLIENT,
      }),
    ],
  } satisfies BetterAuthOptions;
}

export function createAuth(env: Env) {
  return betterAuth({ ...authOptions(env, env.DB), database: env.DB });
}

export type Auth = ReturnType<typeof createAuth>;
