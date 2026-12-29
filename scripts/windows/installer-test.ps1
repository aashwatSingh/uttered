# Installs the real setup program silently, checks the result, upgrades over a running
# copy, uninstalls and looks for leftovers.
#   installer-test.ps1 -Installer <setup.exe> [-SkipSelfTest]
param([Parameter(Mandatory)][string]$Installer, [switch]$SkipSelfTest)
$ErrorActionPreference = "Stop"
$script:failures = @()
function Check($ok, $what) {
  if ($ok) { Write-Host "ok    $what" } else { Write-Host "FAIL  $what"; $script:failures += $what }
}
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

try {
  Check ((Run $Installer "/S" 300) -eq 0) "silent install exits 0 without elevation prompts"
  $entry = UninstallEntry HKCU
  Check ($null -ne $entry) "per-user entry in Installed apps"
  Check ($null -eq (UninstallEntry HKLM)) "nothing registered for all users"
  if ($null -eq $entry) { throw "not installed" }
  $dir = $entry.InstallLocation.Trim('"')
  Check ($dir.StartsWith($env:LOCALAPPDATA)) "installed under the user profile: $dir"
  $exe = Join-Path $dir "uttered.exe"
  Check (Test-Path $exe) "uttered.exe is there"
  $menu = Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter "Uttered.lnk" -ErrorAction SilentlyContinue
  Check ($null -ne $menu) "Start menu entry"
  $info = (Get-Item $exe).VersionInfo
  Check ($info.ProductName -eq "Uttered" -and $info.ProductVersion) "version info: $($info.ProductName) $($info.ProductVersion)"

  node "$PSScriptRoot\check-imports.mjs" $dir
  Check ($LASTEXITCODE -eq 0) "no runtime missing on a clean Windows"

  $notices = Join-Path $dir "THIRD-PARTY-LICENSES.txt"
  $text = if (Test-Path $notices) { Get-Content $notices -Raw } else { "" }
  Check ($text -match "SCOWL" -and $text -match "CC BY 4.0" -and $text -match "Open Font License" -and $text -match "Rust crates") "licences are installed with the app"
  $files = Get-ChildItem $dir -Recurse -File
  $size = ($files | Measure-Object Length -Sum).Sum
  Write-Host "::notice title=installed size::$([math]::Round($size / 1MB)) MB: $(($files | ForEach-Object Name) -join ', ')"

  if ($SkipSelfTest) {
    Write-Host "::warning title=self test::the app has no --self-test yet, so it was not run"
  } else {
    $log = Join-Path $env:RUNNER_TEMP "self-test.txt"
    $p = Start-Process -FilePath $exe -ArgumentList "--self-test" -WorkingDirectory $env:TEMP -PassThru -RedirectStandardOutput $log -RedirectStandardError "$log.err"
    $done = $p.WaitForExit(120000)
    if (-not $done) { $p.Kill() }
    $text = (Get-Content $log, "$log.err" -ErrorAction SilentlyContinue) -join "`n"
    Write-Host $text
    Write-Host "::notice title=self test output::$($text -replace '%','%25' -replace "`r?`n",'%0A')"
    Check ($done -and $p.ExitCode -eq 0) "--self-test from the installed folder exits 0"
  }

  $app = Start-Process -FilePath $exe -PassThru
  Start-Sleep -Seconds 8
  Check (-not $app.HasExited) "app starts and keeps running"
  Check ((Run $Installer "/S" 300) -eq 0) "upgrade over a running copy exits 0"
  Check (Test-Path $exe) "uttered.exe still there after upgrade"
  Check (@(UninstallEntry HKCU).Count -eq 1) "still one entry after upgrade"

  # Stands in for a saved API key, which only the "delete data" choice may remove.
  cmdkey /generic:polish-key.app.uttered.desktop /user:polish-key /pass:test | Out-Null
  $data = "$env:LOCALAPPDATA\app.uttered.desktop"
  Check (Test-Path $data) "the app has written its data"
  Start-Process -FilePath $exe | Out-Null
  Start-Sleep -Seconds 5
  # The uninstaller copies itself elsewhere and returns at once, so wait for the folder.
  Run (Join-Path $dir "uninstall.exe") "/S" 120 | Out-Null
  # Files go first, then shortcuts and registry entries, so wait for the whole program.
  Start-Sleep -Seconds 3
  for ($i = 0; $i -lt 90 -and (Uninstaller); $i++) { Start-Sleep -Seconds 1 }
  Start-Sleep -Seconds 2
  Check (-not (Test-Path $dir)) "install folder removed"
  if (Test-Path $dir) { Get-ChildItem $dir -Recurse | ForEach-Object { Write-Host "left: $($_.FullName)" } }
  Check ($null -eq (UninstallEntry HKCU)) "entry removed from Installed apps"
  Check (-not (Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter "Uttered.lnk" -ErrorAction SilentlyContinue)) "Start menu entry removed"
  $run = (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -ErrorAction SilentlyContinue).Uttered
  Check (-not $run) "no open-at-login entry left"
  Check (-not (Get-Process uttered -ErrorAction SilentlyContinue)) "no process left"
  Check (Test-Path $data) "history and models are kept when not asked to delete them"
  Check ((cmdkey /list) -match "polish-key.app.uttered.desktop") "saved key kept when not asked to delete"

  # Install once more and uninstall by hand, with the box ticked.
  Check ((Run $Installer "/S" 300) -eq 0) "install again"
  Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
  $auto = [System.Windows.Automation.AutomationElement]
  function Find($from, $name, $scope = "Descendants", $seconds = 30) {
    $condition = New-Object System.Windows.Automation.PropertyCondition($auto::NameProperty, $name)
    for ($i = 0; $i -lt $seconds * 2; $i++) {
      $found = $from.FindFirst([System.Windows.Automation.TreeScope]$scope, $condition)
      if ($found) { return $found }
      Start-Sleep -Milliseconds 500
    }
    throw "the uninstaller shows no '$name'"
  }
  Start-Process (Join-Path $dir "uninstall.exe") | Out-Null
  # Look for the window of the copy.
  $window = $null
  for ($i = 0; $i -lt 60 -and -not $window; $i++) {
    Start-Sleep -Milliseconds 500
    $copy = Uninstaller | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
    if ($copy) { $window = $auto::FromHandle($copy.MainWindowHandle); Write-Host "uninstaller window: '$($copy.MainWindowTitle)' of $($copy.ProcessName)" }
  }
  if (-not $window) {
    $seen = Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -or $_.ProcessName -match "^(un|au_)" } | ForEach-Object { "$($_.ProcessName) '$($_.MainWindowTitle)'" }
    throw "the uninstaller opened no window. Windows and uninstall processes: $($seen -join '; ')"
  }
  $box = Find $window "Delete the application data"
  $box.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
  (Find $window "Uninstall").GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  for ($i = 0; $i -lt 60 -and (Test-Path $exe); $i++) { Start-Sleep -Seconds 1 }
  Start-Sleep -Seconds 8
  $close = $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, (New-Object System.Windows.Automation.PropertyCondition($auto::NameProperty, "Close")))
  if ($close) { try { $close.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() } catch { } }
  Check (-not (Test-Path $dir)) "ticked: install folder removed"
  foreach ($path in $data, "$env:APPDATA\app.uttered.desktop") {
    Check (-not (Test-Path $path)) "ticked: $path removed"
    if (Test-Path $path) { Get-ChildItem $path -Recurse | Select-Object -First 20 | ForEach-Object { Write-Host "left: $($_.FullName)" } }
  }
  Check (-not ((cmdkey /list) -match "polish-key.app.uttered.desktop")) "ticked: saved key removed"
} catch {
  $script:failures += "$_"
}

if ($script:failures.Count) {
  Write-Host "::error title=installer test failed::$($script:failures -join '%0A')"
  exit 1
}
Write-Host "::notice title=installer::install, upgrade and uninstall passed"
