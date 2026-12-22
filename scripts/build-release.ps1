# Build the installer that goes on GitHub Releases: the tray app plus the hook the agents run.
#
#   powershell -File scripts/build-release.ps1
#
# Builds into target/dist, so the daily daemon in target/release can keep running.
# Keep this file ASCII-only: Windows PowerShell 5.1 mis-parses non-ASCII chars.

$root = Split-Path $PSScriptRoot -Parent
$oldTarget = $env:CARGO_TARGET_DIR
$oldFlags = $env:RUSTFLAGS

Push-Location $root
try {
  # The hook goes into its own folder: Tauri copies it next to app.exe while building.
  # Static CRT, so it also starts on PCs without the Visual C++ runtime (Tauri does this for the app).
  $env:CARGO_TARGET_DIR = Join-Path $root "target\dist-hook"
  $env:RUSTFLAGS = "-C target-feature=+crt-static"
  cargo build --release -p hook
  if ($LASTEXITCODE -ne 0) { throw "hook build failed" }

  $env:CARGO_TARGET_DIR = Join-Path $root "target\dist"
  $env:RUSTFLAGS = $oldFlags
  Set-Location (Join-Path $root "app")
  npx tauri build --config src-tauri/tauri.release.conf.json
  if ($LASTEXITCODE -ne 0) { throw "app build failed" }
} finally {
  $env:CARGO_TARGET_DIR = $oldTarget
  $env:RUSTFLAGS = $oldFlags
  Pop-Location
}

Get-ChildItem (Join-Path $root "target\dist\release\bundle\nsis\*.exe") | ForEach-Object { Write-Output $_.FullName }
