# practice server

The site behind [practice.jannchie.com](https://practice.jannchie.com): a Cloudflare Worker with D1 and [Better Auth](https://better-auth.com) (passkeys, GitHub, and the device authorization flow the desktop app signs in with). The pages in `web/` are a Vue app built with [Roku UI](https://www.npmjs.com/package/@roku-ui/vue) and served as static assets.

| Path | |
|---|---|
| `/u/<name>/calendar.svg` | Calendar of the past year |
| `/u/<name>/<metric>.svg` | Badge drawn by shields.jannchie.com; `style`, `label`, `color` and `label_color` are passed to it |
| `/u/<name>/shield.json?metric=week` | shields.io endpoint JSON; `metric` is `today`, `week`, `month`, `total` or `streak` |
| `/api/upload` | The app's daily totals, with its upload token |

## Develop

```powershell
pnpm install
pnpm exec wrangler d1 migrations apply practice --local
pnpm build    # or `pnpm exec vite build --watch` beside wrangler dev
pnpm exec wrangler dev --ip localhost --local-upstream localhost:8787
```

`.dev.vars` needs `BETTER_AUTH_SECRET` and `BASE_URL=http://localhost:8787`. Point the app at it with `PRACTICE_TIMER_SERVER=http://localhost:8787`.

After changing the auth options, regenerate Better Auth's tables with `node scripts/schema.ts` and add a migration.

## Deploy

```powershell
powershell -File deploy.ps1
```

GitHub sign-in needs an OAuth App with the callback `https://practice.jannchie.com/api/auth/callback/github`, and its id and secret set with `wrangler secret put GITHUB_CLIENT_ID` and `GITHUB_CLIENT_SECRET`.
