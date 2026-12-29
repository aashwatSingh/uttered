# Drives the real setup program through its pages, as a person would, and takes a picture of
# each one. Installs into a folder with a space and an accent, upgrades over a running copy,
# moves, uninstalls, and looks for leftovers.
#   installer-test.ps1 -Installer <setup.exe> [-Screens <folder>] [-SkipSelfTest]
param([Parameter(Mandatory)][string]$Installer, [string]$Screens = "installer-screens", [switch]$SkipSelfTest)
$ErrorActionPreference = "Stop"
$script:failures = @()
$script:log = @()
New-Item -ItemType Directory -Force $Screens | Out-Null

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
  delegate bool Each(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, Each e, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr h);
  [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll", EntryPoint = "SendMessageW")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll", EntryPoint = "SendMessageW", CharSet = CharSet.Unicode)] static extern IntPtr Read(IntPtr h, uint m, IntPtr w, StringBuilder l);
  [DllImport("user32.dll", EntryPoint = "SendMessageW", CharSet = CharSet.Unicode)] public static extern IntPtr Write(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out Rect r, int size);
  public static string Text(IntPtr h) { var s = new StringBuilder(2048); Read(h, 0x000D, (IntPtr)s.Capacity, s); return s.ToString(); }
  public static IntPtr[] Top(uint pid) {
    var found = new List<IntPtr>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) found.Add(h); return true; }, IntPtr.Zero);
    return found.ToArray();
  }
  public static IntPtr[] Children(IntPtr parent) {
    var found = new List<IntPtr>();
    EnumChildWindows(parent, (h, l) => { if (IsWindowVisible(h)) found.Add(h); return true; }, IntPtr.Zero);
    return found.ToArray();
  }
}
"@

function Note($line) { Write-Host $line; $script:log += $line }
function Check($ok, $what) {
  if ($ok) { Note "ok    $what" } else { Note "FAIL  $what"; $script:failures += $what }
}
function Wait($what, $test, $seconds = 60) {
  for ($i = 0; $i -lt $seconds * 4; $i++) {
    $result = & $test
    if ($result) { return $result }
    Start-Sleep -Milliseconds 250
  }
  Shot "failed"
  throw "waited $seconds s for $what"
}
# A picture of one window, or of the whole screen.
function Shot($name, $window = [IntPtr]::Zero) {
  Start-Sleep -Milliseconds 700
  $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  if ($window -ne [IntPtr]::Zero) {
    [Win]::SetForegroundWindow($window) | Out-Null
    Start-Sleep -Milliseconds 300
    $r = New-Object Win+Rect
    [Win]::DwmGetWindowAttribute($window, 9, [ref]$r, 16) | Out-Null
    $area = New-Object System.Drawing.Rectangle($r.Left, $r.Top, ($r.Right - $r.Left), ($r.Bottom - $r.Top))
  }
  $bitmap = New-Object System.Drawing.Bitmap($area.Width, $area.Height)
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
  $bitmap.Save((Join-Path (Resolve-Path $Screens) "$name.png"))
  $graphics.Dispose(); $bitmap.Dispose()
}

# --- the pages of setup and uninstall ---------------------------------------------------
function WindowOf($process) { Wait "a window of $($process.ProcessName)" { [Win]::Top($process.Id) | Select-Object -First 1 } }
# NSIS numbers its controls: 1 is Next, Install or Finish; 1006 the text on top of a page;
# 1019 the folder box.
function Control($window, $id) { [Win]::Children($window) | Where-Object { [Win]::GetDlgCtrlID($_) -eq $id } | Select-Object -First 1 }
function ByText($window, $pattern) { [Win]::Children($window) | Where-Object { ([Win]::Text($_) -replace '&', '') -match $pattern } | Select-Object -First 1 }
function Click($control) { [Win]::PostMessage($control, 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
function Checked($control) { [Win]::SendMessage($control, 0x00F0, [IntPtr]::Zero, [IntPtr]::Zero).ToInt32() -eq 1 }
function Page($window, $pattern) { Wait "a page saying '$pattern'" { ByText $window $pattern } | Out-Null }
function Next($window) { Click (Wait "the button to be ready" { $b = Control $window 1; if ($b -and [Win]::IsWindowEnabled($b)) { $b } }) }
function Folder($window) { [Win]::Text((Control $window 1019)) }
function TypeFolder($window, $path) {
  [Win]::Write((Control $window 1019), 0x000C, [IntPtr]::Zero, $path) | Out-Null
  Start-Sleep -Milliseconds 700
}
# After "Install": answer the question about a running copy, then wait for the progress to end.
function Installed($setup, $window) {
  Wait "setup to finish" {
    foreach ($other in [Win]::Top($setup.Id) | Where-Object { $_ -ne $window }) {
      $ok = Control $other 1
      if ($ok) { Note "      asked: $((([Win]::Children($other) | ForEach-Object { [Win]::Text($_) }) -join ' ').Trim())"; Click $ok }
    }
    $b = Control $window 1
    $b -and [Win]::IsWindowEnabled($b) -and (ByText $window "successfully|Installation Complete|Completed")
  } 180 | Out-Null
}

# --- what is on the computer ---------------------------------------------------------------
function Run($file, $arguments, $seconds) {
  $p = Start-Process -FilePath $file -ArgumentList $arguments -PassThru
  if (-not $p.WaitForExit($seconds * 1000)) { $p.Kill(); throw "$file $arguments did not finish in $seconds s" }
  return $p.ExitCode
}
# The uninstaller runs as a copy of itself: Un.exe, Un_A.exe or Au_.exe.
function Uninstaller { Get-Process | Where-Object { $_.ProcessName -match "^(un|au)(_.*)?$" } }
function UninstallEntry($hive) {
  Get-ItemProperty "${hive}:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*" -ErrorAction SilentlyContinue |
    Where-Object { $_.DisplayName -eq "Uttered" }
}
function InstallFolder { $e = UninstallEntry HKCU; if ($e) { $e.InstallLocation.Trim('"') } }
function StartMenu { Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter "Uttered.lnk" -ErrorAction SilentlyContinue }
function StopApp { Get-Process uttered -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Seconds 1 }
function SilentUninstall($dir) {
  Run (Join-Path $dir "uninstall.exe") "/S" 120 | Out-Null
  # The uninstaller copies itself elsewhere and returns at once. Files go first, then
  # shortcuts and registry entries, so wait for the whole program.
  Start-Sleep -Seconds 3
  Wait "the uninstaller to end" { -not (Uninstaller) } 90 | Out-Null
  Start-Sleep -Seconds 2
}

$e = [char]0xE9
$default = "$env:LOCALAPPDATA\Uttered"
$custom = "$env:LOCALAPPDATA\My Apps $e\Uttered"
$moved = "$env:LOCALAPPDATA\Moved $e\Uttered"
$locked = "$env:RUNNER_TEMP\locked"
$data = "$env:LOCALAPPDATA\app.uttered.desktop"

try {
  # A folder that already holds something of the person's own.
  New-Item -ItemType Directory -Force $custom, $locked | Out-Null
  Set-Content "$custom\my notes.txt" "not ours"
  icacls $locked /deny "$($env:USERNAME):(OI)(CI)(WD,AD)" | Out-Null

  # --- 1. A first install, by hand ---
  $setup = Start-Process -FilePath $Installer -PassThru
  $window = WindowOf $setup
  Page $window "Set up Uttered"
  Shot "01-welcome" $window
  Next $window

  Page $window "Destination Folder"
  Check ((Folder $window) -eq $default) "the folder offered is $default, was $(Folder $window)"
  # The number must be the installed size, about 43 MB, and not something far off.
  $space = ByText $window "Space required"
  $needed = if ($space) { [Win]::Text($space) }
  $mb = 0
  if ($needed -match "([\d.,]+)\s*(KB|MB|GB)") {
    $mb = [double]($Matches[1] -replace ',', '.') * @{ KB = 1 / 1024; MB = 1; GB = 1024 }[$Matches[2]]
  }
  Check ($mb -ge 30 -and $mb -le 80) "the space needed is shown and is between 30 and 80 MB: $needed"
  Shot "02-folder" $window

  TypeFolder $window "$locked\Uttered"
  Check (-not [Win]::IsWindowEnabled((Control $window 1))) "a folder that cannot be written to: Install is greyed out"
  Check ([Win]::Text((Control $window 1006)) -match "not allowed to write") "and the page says why: $([Win]::Text((Control $window 1006)))"
  Shot "03-folder-refused" $window

  TypeFolder $window $custom
  Check ([Win]::IsWindowEnabled((Control $window 1))) "a folder of one's own: Install is ready again"
  Check (([Win]::Text((Control $window 1)) -replace '&', '') -eq "Install") "the button says Install"
  Shot "04-folder-chosen" $window
  Next $window

  Installed $setup $window
  Shot "05-installed" $window
  Next $window

  Page $window "Uttered is ready"
  $start = ByText $window "^Start Uttered$"
  Check ($start -and (Checked $start)) "the last page has 'Start Uttered', ticked"
  Shot "06-finish" $window
  Next $window

  # Uttered must come up in front, not behind other windows or only in the tray.
  $app = Wait "Uttered to start" { Get-Process uttered -ErrorAction SilentlyContinue | Select-Object -First 1 }
  Start-Sleep -Seconds 8
  Shot "07-first-start"
  $front = [uint32]0
  [Win]::GetWindowThreadProcessId([Win]::GetForegroundWindow(), [ref]$front) | Out-Null
  Check ($front -eq $app.Id) "after Finish, Uttered's window is in front (front is $((Get-Process -Id $front -ErrorAction SilentlyContinue).ProcessName))"

  # --- 2. What landed ---
  Check ((InstallFolder) -eq $custom) "installed in the folder chosen: $(InstallFolder)"
  Check ($null -eq (UninstallEntry HKLM)) "nothing registered for all users"
  $exe = "$custom\uttered.exe"
  Check (Test-Path $exe) "uttered.exe is there"
  Check ([bool](StartMenu)) "Start menu entry"
  $info = (Get-Item $exe).VersionInfo
  Check ($info.ProductName -eq "Uttered" -and $info.ProductVersion) "version info: $($info.ProductName) $($info.ProductVersion)"
  node "$PSScriptRoot\check-imports.mjs" $custom
  Check ($LASTEXITCODE -eq 0) "no runtime missing on a clean Windows"
  $notices = Join-Path $custom "THIRD-PARTY-LICENSES.txt"
  $text = if (Test-Path $notices) { Get-Content $notices -Raw } else { "" }
  Check ($text -match "SCOWL" -and $text -match "CC BY 4.0" -and $text -match "Open Font License" -and $text -match "Rust crates") "licences are installed with the app"
  $files = Get-ChildItem $custom -Recurse -File
  $size = ($files | Measure-Object Length -Sum).Sum
  Write-Host "::notice title=installed size::$([math]::Round($size / 1MB)) MB: $(($files | ForEach-Object Name) -join ', ')"

  if ($SkipSelfTest) {
    Write-Host "::warning title=self test::the app has no --self-test yet, so it was not run"
  } else {
    $out = Join-Path $env:RUNNER_TEMP "self-test.txt"
    $p = Start-Process -FilePath $exe -ArgumentList "--self-test" -WorkingDirectory $env:TEMP -PassThru -RedirectStandardOutput $out -RedirectStandardError "$out.err"
    $done = $p.WaitForExit(120000)
    if (-not $done) { $p.Kill() }
    $text = (Get-Content $out, "$out.err" -ErrorAction SilentlyContinue) -join "`n"
    Write-Host $text
    Write-Host "::notice title=self test output::$($text -replace '%','%25' -replace "`r?`n",'%0A')"
    Check ($done -and $p.ExitCode -eq 0) "--self-test from a folder with a space and an accent exits 0"
  }

  # --- 3. Upgrade over the running copy, by hand ---
  # The installed copy is made to look older, and given a history to keep.
  $key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Uttered"
  Set-ItemProperty $key DisplayVersion "0.0.1"
  New-Item -ItemType Directory -Force $data | Out-Null
  Set-Content "$data\upgrade-marker.txt" "my history"
  if (-not (Get-Process uttered -ErrorAction SilentlyContinue)) { Start-Process $exe; Start-Sleep -Seconds 5 }
  $setup = Start-Process -FilePath $Installer -PassThru
  $window = WindowOf $setup
  Page $window "Set up Uttered"
  Next $window
  Page $window "already installed"
  $keep = ByText $window "^Do not uninstall$"
  Check ($keep -and (Checked $keep)) "an upgrade installs over the old copy unless asked not to"
  Shot "08-already-installed" $window
  Next $window
  Page $window "Destination Folder"
  Check ((Folder $window) -eq $custom) "the folder chosen before is offered again: $(Folder $window)"
  Shot "09-folder-again" $window
  Next $window
  Installed $setup $window
  Next $window
  Page $window "Uttered is ready"
  Click (ByText $window "^Start Uttered$")
  Start-Sleep -Milliseconds 500
  Next $window
  Check ($setup.WaitForExit(30000)) "setup closes"
  Check (Test-Path $exe) "uttered.exe still there"
  Check (@(UninstallEntry HKCU).Count -eq 1) "still one entry in Installed apps"
  Check ((InstallFolder) -eq $custom) "the upgrade kept the folder"
  Check ((UninstallEntry HKCU).DisplayVersion -ne "0.0.1") "and the new version is registered"
  Check ((Get-Content "$data\upgrade-marker.txt" -ErrorAction SilentlyContinue) -eq "my history") "and the history is untouched"

  # --- 4. Silent installs, as an update does them ---
  Start-Process $exe; Start-Sleep -Seconds 5
  Check ((Run $Installer "/S" 300) -eq 0) "silent upgrade over a running copy exits 0"
  Check ((InstallFolder) -eq $custom -and -not (Test-Path "$default\uttered.exe")) "silent upgrade keeps the folder"
  Check ((Run $Installer "/S /D=$locked\Uttered" 300) -ne 0) "silent install into a folder that cannot be written to fails"
  Check ((InstallFolder) -eq $custom -and (Test-Path $exe)) "and leaves the installed copy alone"

  # /D= must come last and takes no quotes.
  Check ((Run $Installer "/S /D=$moved" 300) -eq 0) "install into another folder"
  Check ((InstallFolder) -eq $moved -and (Test-Path "$moved\uttered.exe")) "it is there"
  Check (-not (Test-Path $exe) -and -not (Test-Path "$custom\uninstall.exe")) "the old copy is gone"
  Check (Test-Path "$custom\my notes.txt") "the person's file in the old folder is still there"
  Check ((Run $Installer "/S /D=$custom" 300) -eq 0) "and back again"
  Check (-not (Test-Path (Split-Path $moved))  -or -not (Test-Path $moved)) "the other folder is gone"

  # --- 5. Uninstall, keeping the data ---
  # Stands in for a saved API key, which only the "delete data" choice may remove.
  cmdkey /generic:polish-key.app.uttered.desktop /user:polish-key /pass:test | Out-Null
  Check (Test-Path $data) "the app has written its data"
  Start-Process $exe; Start-Sleep -Seconds 5
  SilentUninstall $custom
  Check (-not (Test-Path $exe) -and -not (Test-Path "$custom\uninstall.exe") -and -not (Test-Path $notices)) "our files are gone"
  $left = @(Get-ChildItem $custom -Recurse -Force -ErrorAction SilentlyContinue | ForEach-Object Name)
  Check ($left.Count -eq 1 -and $left[0] -eq "my notes.txt") "only the person's own file is left: $($left -join ', ')"
  Check ($null -eq (UninstallEntry HKCU)) "entry removed from Installed apps"
  Check (-not (StartMenu)) "Start menu entry removed"
  $run = (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -ErrorAction SilentlyContinue).Uttered
  Check (-not $run) "no open-at-login entry left"
  Check (-not (Get-Process uttered -ErrorAction SilentlyContinue)) "no process left"
  Check (Test-Path $data) "history and models are kept when not asked to delete them"
  Check ((cmdkey /list) -match "polish-key.app.uttered.desktop") "saved key kept when not asked to delete"

  # --- 6. Uninstall by hand, with the box ticked ---
  Check ((Run $Installer "/S" 300) -eq 0) "install again"
  $dir = InstallFolder
  Check ($dir -eq $default) "after an uninstall the usual folder is used again: $dir"
  Start-Process "$dir\uninstall.exe" | Out-Null
  $copy = Wait "the uninstaller's window" { Uninstaller | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1 }
  $window = $copy.MainWindowHandle
  $box = Wait "the box to delete data" { ByText $window "Delete the application data" }
  Click $box
  Wait "the box to be ticked" { Checked $box } 10 | Out-Null
  Shot "10-uninstall" $window
  Next $window
  Wait "the files to go" { -not (Test-Path "$dir\uttered.exe") } 90 | Out-Null
  Start-Sleep -Seconds 8
  Shot "11-uninstalled" $window
  $close = Control $window 1
  if ($close -and [Win]::IsWindowEnabled($close)) { Click $close }
  Check (-not (Test-Path $dir)) "ticked: install folder removed"
  foreach ($path in $data, "$env:APPDATA\app.uttered.desktop") {
    Check (-not (Test-Path $path)) "ticked: $path removed"
    if (Test-Path $path) { Get-ChildItem $path -Recurse | Select-Object -First 20 | ForEach-Object { Note "left: $($_.FullName)" } }
  }
  Check (-not ((cmdkey /list) -match "polish-key.app.uttered.desktop")) "ticked: saved key removed"
} catch {
  Note "FAIL  $_ (line $($_.InvocationInfo.ScriptLineNumber))"
  $script:failures += "$_ (line $($_.InvocationInfo.ScriptLineNumber))"
  try { Shot "failed" } catch { }
} finally {
  StopApp
  icacls $locked /remove:d $env:USERNAME | Out-Null
  $script:log | Set-Content (Join-Path $Screens "results.txt")
}

if ($script:failures.Count) {
  Write-Host "::error title=installer test failed::$($script:failures -join '%0A')"
  exit 1
}
Write-Host "::notice title=installer::the pages, install, upgrade, move and uninstall passed"
