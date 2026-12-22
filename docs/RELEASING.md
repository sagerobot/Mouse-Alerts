# Releasing Mouse Alerts

## The short version (what releases use now)

    powershell -File scripts/build-release.ps1

This builds `target/dist/release/bundle/nsis/Mouse Alerts_X.Y.Z_x64-setup.exe`, with the hook
inside. It doesn't touch `target/release`, so the daily daemon can keep running. Bump `version` in
`app/src-tauri/tauri.conf.json`, `app/package.json` and `Cargo.toml` first, then upload the file
with `gh release create vX.Y.Z`.

These releases can't update themselves. The rest of this page is for switching that on; it needs a
signing key, and `createUpdaterArtifacts` removed from `app/src-tauri/tauri.release.conf.json`.

## Self-updating releases

The daemon can update itself from GitHub Releases (Tauri updater plugin). This is the
by-hand process for cutting a release. Automate later if desired.

## One-time signing setup

1. Generate an updater keypair (do this once, ever):

       cd app
       npx tauri signer generate -w %USERPROFILE%\.tauri\mouse-alerts.key

2. Copy the **public key** it prints into `app/src-tauri/tauri.conf.json` ->
   `plugins.updater.pubkey` (replacing the placeholder). Commit that change.
3. Back up the **private key file** and its password OUTSIDE this repo (password
   manager). If you lose it, existing installs can no longer verify updates.
4. NEVER commit the private key.

## Cutting a release

1. Bump `version` in `app/src-tauri/tauri.conf.json` (and `app/package.json` to match).
   Commit: `chore(release): vX.Y.Z`.
2. Stop the running daemon (it locks the exe):

       Get-Process app | Stop-Process -Force

3. Set the signing key env vars for this shell (PowerShell):

       $env:TAURI_SIGNING_PRIVATE_KEY = Get-Content -Raw "$env:USERPROFILE\.tauri\mouse-alerts.key"
       $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "<the password you set>"

4. Build the SHARED release (feature on, WITH bundling so it produces the installer,
   the .sig, and latest.json):

       cd app
       npx tauri build --features updater

   Pass `--config src-tauri/tauri.release.conf.json` as well, or the installer has no hook in it.

   Artifacts land under `target/release/bundle/nsis/`:
   - `Mouse Alerts_X.Y.Z_x64-setup.exe`
   - `Mouse Alerts_X.Y.Z_x64-setup.exe.sig`
   - `latest.json`

5. Create the GitHub Release and upload the three files:

       git tag vX.Y.Z
       git push origin vX.Y.Z
       gh release create vX.Y.Z `
         "src-tauri/target/release/bundle/nsis/Mouse Alerts_X.Y.Z_x64-setup.exe" `
         "src-tauri/target/release/bundle/nsis/Mouse Alerts_X.Y.Z_x64-setup.exe.sig" `
         "src-tauri/target/release/bundle/nsis/latest.json" `
         --title "vX.Y.Z" --notes "What changed..."

   The updater endpoint resolves `releases/latest/download/latest.json`, so the newest
   release is picked up automatically.

## Verifying an update end-to-end

1. Install an OLDER shared build (e.g. vX.Y.(Z-1)) via its `-setup.exe`. This is the
   "user" copy; it lives in `%LOCALAPPDATA%`, separate from your repo build.
2. Publish vX.Y.Z as above.
3. Launch the installed copy. Within a few seconds the tray menu should gain
   "Install update (vX.Y.Z)", and General → Updates in the settings should show it.
4. Click Install -> watch the % -> click Restart now -> the daemon relaunches on vX.Y.Z
   (confirm via the panel's Current version).

## Dev vs release builds (IMPORTANT)

- Your daily driver / dogfood build: `npx tauri build --no-bundle` (updater feature OFF,
  no bundling, no signing key needed). This build NEVER self-updates. Keep running it
  from the repo's `target/release/app.exe` as always.
- Do NOT install the shared build on your dev machine, or the installed copy and the
  repo copy will both try to own autostart and the `\\.\pipe\mouse-alerts` pipe. Test
  the installed flow in a throwaway way only.
