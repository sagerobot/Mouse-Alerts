# Build what goes on GitHub Releases: the installer (the tray app plus the hook the agents run),
# and latest.json, which tells the installed copies that there is a new version.
#
#   powershell -File scripts/build-release.ps1 -Notes <file with what is new>
#
# Both end up in target/dist/upload. The notes are shown in the app as plain text, so keep them short.
# Builds into target/dist, so the daily daemon in target/release can keep running.
# Keep this file ASCII-only: Windows PowerShell 5.1 mis-parses non-ASCII chars.

param([Parameter(Mandatory = $true)][string]$Notes)

$root = Split-Path $PSScriptRoot -Parent
$news = [IO.File]::ReadAllText((Resolve-Path $Notes)).Trim()
$key = Join-Path $env:USERPROFILE ".tauri\mouse-alerts.key"
if (-not (Test-Path $key)) { throw "The signing key is missing: $key. See docs/RELEASING.md." }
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
  $env:TAURI_SIGNING_PRIVATE_KEY = $key
  Set-Location (Join-Path $root "app")
  npx tauri build --ci --config src-tauri/tauri.release.conf.json # --ci: or it asks for the password the key doesn't have
  if ($LASTEXITCODE -ne 0) { throw "app build failed" }
} finally {
  $env:CARGO_TARGET_DIR = $oldTarget
  $env:RUSTFLAGS = $oldFlags
  $env:TAURI_SIGNING_PRIVATE_KEY = $null
  Pop-Location
}

$version = (Get-Content -Raw (Join-Path $root "app\src-tauri\tauri.conf.json") | ConvertFrom-Json).version
$setup = Join-Path $root "target\dist\release\bundle\nsis\Mouse Alerts_${version}_x64-setup.exe"
$file = "Mouse.Alerts_${version}_x64-setup.exe" # GitHub would put the dot there itself
$upload = Join-Path $root "target\dist\upload"
if (Test-Path $upload) { Remove-Item -Recurse $upload }
New-Item -ItemType Directory $upload | Out-Null
Copy-Item $setup (Join-Path $upload $file)
$latest = @{
  version = $version
  notes = $news
  pub_date = [DateTime]::UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ")
  platforms = @{ "windows-x86_64" = @{
    signature = [IO.File]::ReadAllText("$setup.sig").Trim()
    url = "https://github.com/sagerobot/Mouse-Alerts/releases/download/v$version/$file"
  } }
}
[IO.File]::WriteAllText((Join-Path $upload "latest.json"), ($latest | ConvertTo-Json -Depth 5)) # UTF-8 without a BOM
Get-ChildItem $upload | ForEach-Object { Write-Output $_.FullName }
