# Deploys with the wrangler OAuth login. Run from anywhere: powershell -File server/deploy.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
# An API token in the environment would take precedence over the OAuth login
$env:CLOUDFLARE_API_TOKEN = ''
# No prompts: wrangler confirms by itself when not interactive
$env:CI = 'true'
# Some security software blocks the esbuild inside node_modules from writing files;
# set ESBUILD_BINARY_PATH to a copy elsewhere if the build fails with "Access is denied".
pnpm exec wrangler d1 migrations apply practice --remote
if (-not (pnpm exec wrangler secret list | Select-String BETTER_AUTH_SECRET)) {
  $bytes = New-Object byte[] 32; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
  [Convert]::ToBase64String($bytes) | pnpm exec wrangler secret put BETTER_AUTH_SECRET
}
pnpm build
if ($LASTEXITCODE) { exit $LASTEXITCODE }
pnpm exec wrangler deploy
