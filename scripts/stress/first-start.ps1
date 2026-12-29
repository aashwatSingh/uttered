# Starts Uttered for the first time, again and again, and looks closely at any start without a window.
param([string]$Exe, [int]$Minutes = 14, [string]$Label, [switch]$Once)
$ErrorActionPreference = "Continue"
$data = "$env:LOCALAPPDATA\app.uttered.desktop"
$cdb = "C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe"
$out = "stress-out"; New-Item -ItemType Directory -Force $out | Out-Null
$end = (Get-Date).AddMinutes($Minutes); $times = @(); $stuck = 0; $n = 0
while ((Get-Date) -lt $end) {
  $n++
  Get-Process uttered, msedgewebview2 -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Milliseconds 700
  for ($i = 0; $i -lt 10 -and (Test-Path $data); $i++) { Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 200 }
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $p = Start-Process $Exe -PassThru
  $shown = $false
  while ($clock.Elapsed.TotalSeconds -lt 25) {
    Start-Sleep -Milliseconds 100; $p.Refresh()
    if ($p.HasExited) { break }
    if ($p.MainWindowTitle -eq "Uttered") { $shown = $true; break }
  }
  $s = [math]::Round($clock.Elapsed.TotalSeconds, 1)
  if ($shown -and $Once) { "::notice title=$Label::window after $s s"; exit 0 }
  if ($shown) { $times += $s; if ($s -gt 12) { "::warning title=$Label::start $n took $s s" }; continue }
  $stuck++
  $web = @(Get-Process msedgewebview2 -ErrorAction SilentlyContinue).Count
  "::error title=$Label::start $n has no window after $s s; ended: $($p.HasExited) $($p.ExitCode); browser processes: $web"
  "--- uttered.log"; Get-Content "$data\uttered.log" -ErrorAction SilentlyContinue
  if (-not $p.HasExited -and $stuck -le 2 -and (Test-Path $cdb)) {
    "--- threads"
    & $cdb -p $p.Id -y "srv*C:\sym*https://msdl.microsoft.com/download/symbols" -c "~*kn 40; qd" 2>&1 | Select-Object -Last 700 | Tee-Object "$out\$Label-$n.txt"
    $clock2 = [Diagnostics.Stopwatch]::StartNew()
    while ($clock2.Elapsed.TotalSeconds -lt 60) { Start-Sleep 1; $p.Refresh(); if ($p.HasExited -or $p.MainWindowTitle -eq "Uttered") { break } }
    "::error title=$Label::start ${n}: a minute later: window '$($p.MainWindowTitle)' ended $($p.HasExited)"
  }
  if ($Once) { exit 0 }
}
$sorted = $times | Sort-Object
"::notice title=$Label::$n starts, $stuck without a window; median $($sorted[[int]($sorted.Count/2)]) s, slowest $($sorted[-1]) s"
