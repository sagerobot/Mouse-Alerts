# Mouse Alerts — Troubleshooting

Quick fixes for the things most likely to go wrong. Most problems come down to one
question: **is the daemon running?** Start there.

---

## Is the daemon running?

The daemon (the system-tray app) must be running for the alert to appear. Check it:

```powershell
Get-Process app -ErrorAction SilentlyContinue | Select-Object Id, Path
```

- **You see a row** whose `Path` ends in `...\Mouse Alerts\target\release\app.exe` → it's running.
- **Nothing prints** → it's not running. Start it (see below).

You can also confirm the pipe it listens on is live:

```powershell
[System.IO.Directory]::GetFiles("\\.\pipe\") | Where-Object { $_ -like "*mouse-alerts*" }
```

That should print `\\.\pipe\mouse-alerts`. If it doesn't, the daemon isn't up (or crashed).

### Start the daemon

```powershell
Start-Process "C:\Users\sager\Git Repos\Mouse Alerts\target\release\app.exe"
```

> Use `Start-Process` (detached), **not** a plain run from a shell that you'll close.
> See *"Daemon dies when I close the terminal"* below.

It also **autostarts at login**, so normally you don't start it by hand — it's there after a
reboot. To verify autostart is registered:

```powershell
Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "Mouse Alerts"
```

---

## The alert doesn't appear when Claude asks for approval

Work through these in order:

1. **Daemon not running.** The most common cause — see above. When the daemon is down the
   hook *fails safe*: approvals just fall back to the normal terminal prompt. So "no alert +
   terminal prompt still works" almost always means "daemon is down."

2. **You enabled `suppress_in_vscode` and you're in that project's VS Code window.**
   Suppression is **off by default**, so this only applies if you set
   `suppress_in_vscode = true` in `config.toml`. With it on, the alert stays silent while the
   focused window is VS Code for the same project, or that OMP session's terminal tab — click onto another window / your video
   monitor and trigger again to see it. If you didn't set this, skip to the next item.

3. **Hook not registered (or session too old).** The hook lives in
   `C:\Users\<you>\.claude\settings.json` under `hooks.PermissionRequest` (the alert) and
   `hooks.Stop` (the "waiting" nudge). Hook changes only apply to **new or resumed** sessions —
   a session that was already running when you added the hook keeps its old config. Restart
   Claude Code (or `/resume`) and try again.

   > Registered under `PreToolUse` instead of `PermissionRequest`? Then no alert ever appears —
   > the hook's `decision.behavior` output is only honored for `PermissionRequest`. This is the
   > single most common setup mistake; check the event name first.

4. **The tool was auto-allowed, so no prompt was needed.** `PermissionRequest` only fires when
   Claude Code *would* show a permission prompt. If a tool is already allowed by your
   `permissions` rules (allowlist), or you're in a bypass/accept-edits mode, the hook never
   runs and no alert appears — by design. To force an alert, trigger a tool that isn't pre-approved.

5. **Tool isn't in the matcher.** The hook only fires for tools listed in the matcher
   (`Bash|Write|Edit|NotebookEdit|WebFetch|AskUserQuestion`). A tool outside that list won't
   trigger an alert. Add it to the matcher in `settings.json` if you want coverage.

6. **The alert itself failed.** `%APPDATA%\mouse-alerts\box.log` has a `present:` line for every
   alert and a `show:` line when it reached the screen. If the alert doesn't come up within 5 seconds
   the app rebuilds it (`rebuild:` lines), and if that fails it restarts itself and the prompt
   falls back to the terminal. You can force a rebuild with tray → **Reset alert windows**.

7. **Pipe is stale.** If `app.exe` shows in Task Manager but the pipe check above prints
   nothing, the process is wedged — quit it from the tray (or `Stop-Process -Name app`) and
   start it again.

## A "waiting for you" alert didn't appear for every turn

By design, each project gets one: further finished turns update the alert that is already up, and
for 10 seconds after you dismiss it that project stays quiet. Approvals and questions are never
skipped.

---

## The alert appeared but Claude still shows the terminal prompt too

It shouldn't — your click *is* the decision and the terminal prompt should not also appear.
If you see both, the hook returned `ask` rather than `allow`/`deny`, which happens only in the
two deliberate fallback cases:

- **Suppression** (you were in that project's VS Code window), or
- **Fail-safe** (the daemon was unreachable, timed out, or errored).

If neither applies, the daemon may have restarted between the alert showing and your click
landing. Re-trigger; if it's reproducible, check the daemon's stderr (run `app.exe` from a
terminal once to watch its log output).

---

## Daemon dies when I close the terminal

If you launched the daemon from a shell (or a background job) and then closed that shell, the
daemon goes with it. Always launch it **detached**:

```powershell
Start-Process "C:\Users\sager\Git Repos\Mouse Alerts\target\release\app.exe"
```

Or just rely on autostart — after a login it runs independently of any terminal.

---

## My config.toml changes aren't taking effect

The config file is read **once at daemon startup**. After editing
`%APPDATA%\mouse-alerts\config.toml`, **restart the daemon**:

```powershell
Stop-Process -Name app -Force
Start-Process "C:\Users\sager\Git Repos\Mouse Alerts\target\release\app.exe"
```

Also note:
- If the file is **unparseable**, the daemon uses the compiled-in defaults, so a TOML typo looks
  like "my changes did nothing." Your version is kept as `config.toml.bad`, and the error is in
  `box.log`.
- Providing a list for a category **replaces** that category's defaults; omitted categories
  keep theirs. (You don't merge into a default list — you supply the whole list you want.)

---

## A dangerous action wasn't flagged red (or a safe one was)

Risk is classified by matching the command or path against the pattern lists in `config.toml` (or
the defaults), plus a built-in check for risky git commands
([how matching works](../README.md#configuration)). If something wasn't flagged:

- Check whether the command actually contains one of the patterns (e.g. `reset --hard` is a
  pattern; `git reset` alone is not).
- Add your own pattern to the relevant category and restart the daemon.

Over-flagging works the same way in reverse — narrow or remove the offending pattern. The tool
**never auto-approves either way**; classification only changes how the alert *looks* (calm vs.
red + expanded + briefly-held Approve), never whether you must click.

---

## The alert opened on the wrong monitor / off-screen

The alert appears at your cursor, offset by a few pixels, and is **clamped to stay fully on the
monitor under the cursor**. If it ever lands partly off-screen, move your mouse onto the
target monitor before the action triggers. (Earlier spill-onto-second-monitor and
scroll-to-see-buttons issues are fixed; if you see them again, you may be running an old
`app.exe` — rebuild with `npm run tauri build` and relaunch.)

---

## Dev-mode issues

- **Port 1420 in use** — `npm run tauri dev` serves the UI on 1420. If a previous dev run left
  a `node`/vite process behind, free it:
  ```powershell
  Get-NetTCPConnection -LocalPort 1420 -ErrorAction SilentlyContinue |
    ForEach-Object { Stop-Process -Id $_.OwningProcess -Force }
  ```
- **Orphaned `app.exe`** — closing a `tauri dev` shell can leave the app behind. `Stop-Process
  -Name app -Force` to clean up before starting again.
- **Two daemons** — only one process can own `\\.\pipe\mouse-alerts`; the first claims it and
  later instances won't serve. Make sure you don't have both a dev build and the release
  daemon running.
- **Alert window is blank / never appears after a rebuild** — always rebuild the daemon with
  `npm run tauri build` (optionally `-- --no-bundle` to skip installers), **not** a bare
  `cargo build -p app`. A direct cargo build can produce a binary whose WebView2 never loads
  the frontend, so the alert window stays empty and no decision is ever returned.

---

## Turning it off

- **Pause approvals via the alert:** remove the `"hooks"` block from
  `C:\Users\<you>\.claude\settings.json` (approvals return to the terminal). Takes effect in
  new/resumed sessions.
- **Stop the daemon now:** right-click the tray icon → **Quit**, or `Stop-Process -Name app`.
- **Stop autostart:** delete the `Mouse Alerts` value under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, or use the bundled uninstaller if you
  installed via MSI/NSIS.

With the daemon stopped and/or the hook removed, Claude Code behaves exactly as it did before
Mouse Alerts — approvals fall back to the built-in terminal prompt. You're never locked out.

---

See **[INSTALL.md](INSTALL.md)** for setup and **[../README.md](../README.md)** for the overview.
