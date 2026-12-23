# Releasing Mouse Alerts

1. Bump `version` in `app/src-tauri/tauri.conf.json`, `app/package.json`, `app/package-lock.json` (twice, at the
   top) and the root `Cargo.toml`.
2. Write what is new in a text file: a few lines without Markdown, for people see them in the app before they install.
3. Build:

       powershell -File scripts/build-release.ps1 -Notes <that file>

   This makes `target/dist/upload` with the installer (the hook inside) and `latest.json`. It doesn't touch
   `target/release`, so the daily daemon can keep running.
4. Commit, tag and push, then upload **both** files. Without `latest.json` nobody hears of the new version, and
   installed copies can't check for one:

       gh release create vX.Y.Z target/dist/upload/Mouse.Alerts_X.Y.Z_x64-setup.exe target/dist/upload/latest.json --latest --title "Mouse Alerts X.Y.Z" --notes-file <notes for GitHub>

## The signing key

Installed copies only accept an update that is signed with `%USERPROFILE%\.tauri\mouse-alerts.key`. It has no password,
so whoever has the file can sign updates: never commit or share it. Keep a copy somewhere safe outside this PC. If it
is lost, installed copies can't update themselves anymore and everyone has to download the next version by hand.
Its public half is `plugins.updater.pubkey` in `app/src-tauri/tauri.conf.json`.

## How an update goes

The app asks GitHub for `latest.json` when it starts and every 12 hours (`app/src-tauri/src/updater.rs`). A new version
shows as a dot on the settings button and an item in the tray menu; nothing is installed until the user clicks Install.
The installer then ends the app, replaces it and starts it again. Agents in the background run in processes of their
own and go on. Agents may have `mouse-alerts-hook.exe` in use, so `installer-hooks.nsh` renames it before the new one
is written; the next update deletes the renamed one.

## Daily and release builds

- `npx tauri build --no-bundle` (daily) has no updater in it and never updates itself.
- Don't keep the released version installed on the PC you develop on: both copies would want to start with Windows and
  own the `\\.\pipe\mouse-alerts` pipe.
- To test an update, build two versions with an extra `--config` that sets `version` and, under `plugins.updater`, a local
  `endpoints` address and `dangerousInsecureTransportProtocol`. Install the older one, and uninstall it afterwards.
