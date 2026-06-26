# Diagnostic: logs every time Claude Code fires a hook we're testing.
# Registered as `Notification` and `PermissionRequest` command hooks in
# ~/.claude/settings.json, each passing a distinct $Label.
#
# If mouse-alerts-notify.log gets a line, that event type fires in this runtime —
# which tells us which hook to build the Mouse Alerts box on.
param([string]$Label = "EVENT")
$in = ""
try { $in = [Console]::In.ReadToEnd() } catch { }
$log = Join-Path $env:TEMP "mouse-alerts-notify.log"
$stamp = (Get-Date).ToString("o")
Add-Content -LiteralPath $log -Value ("$Label $stamp $in")
