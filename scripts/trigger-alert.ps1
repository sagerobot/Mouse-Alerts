# Fire a real Mouse Alerts alert on demand by injecting a framed Request into the
# daemon's named pipe. Useful for testing the box / pause / exit-fullscreen behavior
# without waiting for a real Claude Code hook event.
#
#   powershell -File scripts/trigger-alert.ps1 -Kind notification -Delay 7
#   powershell -File scripts/trigger-alert.ps1 -Kind notification -LastMessage "All tests pass. Want me to commit?" -UserMessage "add the search shortcut"
#
# -Kind        : notification (Claude is waiting) | question | approval
# -Delay       : seconds to wait before sending, so you can focus a fullscreen video first.
# -LastMessage : primes the per-project turn cache with a fake assistant message, so a
#                subsequent MB5 press over VS Code pops the quick-reply palette (rule-matched
#                canned replies, plus AI suggestions if [quick_reply.ai] is enabled).
# -UserMessage : optional fake preceding user message, sent alongside -LastMessage as extra
#                context for AI suggestions.
#
# Keep this file ASCII-only: Windows PowerShell 5.1 mis-parses non-ASCII chars.

param(
  [string]$Kind = "notification",
  [int]$Delay = 0,
  [string]$Project = "Mouse-Alerts",
  [string]$ProjectDir = "C:\Users\sager\Git Repos\Mouse-Alerts",
  [string]$LastMessage = "",
  [string]$UserMessage = ""
)

if ($Delay -gt 0) {
  Write-Output ("Sending a '" + $Kind + "' alert in " + $Delay + "s - focus your fullscreen video NOW...")
  Start-Sleep -Seconds $Delay
}

if ($Kind -eq "question") {
  $tool = "AskUserQuestion"; $summary = "Which database?"
  $detail = [string]::Join([char]10, @("Postgres", "SQLite", "MySQL"))
} elseif ($Kind -eq "approval") {
  $tool = "Bash"; $summary = "Push to origin/main"; $detail = "git push origin main"
} else {
  $tool = ""; $summary = "Claude is waiting for you"; $detail = ""
}

$req = [ordered]@{
  kind = $Kind; project = $Project; project_dir = $ProjectDir
  tool = $tool; summary = $summary; detail = $detail
}

if ($LastMessage -ne "") {
  $req.last_message = $LastMessage
  $recent = @()
  if ($UserMessage -ne "") {
    $recent += @{ role = "user"; text = $UserMessage }
  }
  $recent += @{ role = "assistant"; text = $LastMessage }
  $req.recent_messages = $recent
}

$json  = ($req | ConvertTo-Json -Compress)
$bytes = [System.Text.Encoding]::UTF8.GetBytes($json)
$len   = [System.BitConverter]::GetBytes([UInt32]$bytes.Length)  # little-endian on Windows

$pipe = New-Object System.IO.Pipes.NamedPipeClientStream(".", "mouse-alerts", [System.IO.Pipes.PipeDirection]::InOut)
try { $pipe.Connect(5000) } catch { Write-Output "ERROR: could not connect to the daemon pipe (is it running?)"; exit 1 }
$pipe.Write($len, 0, 4)
$pipe.Write($bytes, 0, $bytes.Length)
$pipe.Flush()

# Read the response frame (blocks until you click the box).
$rlen = New-Object byte[] 4
$got = $pipe.Read($rlen, 0, 4)
if ($got -eq 4) {
  $n = [System.BitConverter]::ToUInt32($rlen, 0)
  $rbuf = New-Object byte[] $n; $off = 0
  while ($off -lt $n) { $off += $pipe.Read($rbuf, $off, ($n - $off)) }
  Write-Output ("response: " + [System.Text.Encoding]::UTF8.GetString($rbuf))
} else {
  Write-Output "no response frame"
}
$pipe.Dispose()
