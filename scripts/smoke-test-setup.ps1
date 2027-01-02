<#
.SYNOPSIS
  Installs and updates a built setup silently, then tests its uninstall window and checks what
  each step leaves on disk and in the registry. CI runs it on every change.

.EXAMPLE
  ./scripts/smoke-test-setup.ps1 -Setup backend/target/release/bundle/setup/MYLE.exe
#>
param([Parameter(Mandatory = $true)][string]$Setup)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$config = Get-Content (Join-Path $root "backend/tauri.conf.json") -Raw | ConvertFrom-Json
$version = (Get-Content (Join-Path $root "package.json") -Raw | ConvertFrom-Json).version
$binary = $config.mainBinaryName
$publisher = $config.bundle.publisher
$productKey = "HKCU:\Software\$publisher\MakeYourLifeEasier"
$publisherKey = "HKCU:\Software\$publisher"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MakeYourLifeEasier"
# RUNNER_TEMP on CI; %TEMP% may be spelled with 8.3 short names elsewhere.
$base = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
$dir = Join-Path $base "myle-setup-smoke-test\$binary"
$baseFull = [IO.Path]::GetFullPath($base).TrimEnd('\')
$testRootFull = [IO.Path]::GetFullPath((Join-Path $baseFull "myle-setup-smoke-test")).TrimEnd('\')
$dir = [IO.Path]::GetFullPath($dir)
if (-not $dir.StartsWith("$testRootFull\", [StringComparison]::OrdinalIgnoreCase)) {
  throw "Refusing to use an unexpected smoke-test install path: $dir"
}
$backup = Join-Path $baseFull ("myle-setup-smoke-test-restore-" + [guid]::NewGuid().ToString("N"))
if (-not ([IO.Path]::GetFullPath($backup)).StartsWith("$baseFull\", [StringComparison]::OrdinalIgnoreCase)) {
  throw "Refusing to use an unexpected smoke-test backup path: $backup"
}
$shortcutPaths = [ordered]@{
  Desktop = Join-Path ([Environment]::GetFolderPath("Desktop")) "$($config.productName).lnk"
  StartMenu = Join-Path ([Environment]::GetFolderPath("Programs")) "$($config.productName).lnk"
  Startup = Join-Path ([Environment]::GetFolderPath("Startup")) "$($config.productName).lnk"
}

function Assert([bool]$Condition, [string]$What) {
  if (-not $Condition) { throw "FAILED: $What" }
  Write-Host "ok  $What"
}

function Invoke-Silently([string]$Program, [string[]]$Arguments) {
  $process = Start-Process -FilePath $Program -ArgumentList $Arguments -Wait -PassThru
  return $process.ExitCode
}

function Wait-UninstallControl($Parent, [string]$Name, $Scope, $ControlType, [switch]$Enabled) {
  $nameCondition = [System.Windows.Automation.PropertyCondition]::new(
    [System.Windows.Automation.AutomationElement]::NameProperty, $Name
  )
  $typeCondition = [System.Windows.Automation.PropertyCondition]::new(
    [System.Windows.Automation.AutomationElement]::ControlTypeProperty, $ControlType
  )
  # WebView exposes button labels as separate text elements with the same name.
  $condition = [System.Windows.Automation.AndCondition]::new($nameCondition, $typeCondition)
  $deadline = (Get-Date).AddSeconds(30)
  do {
    $control = $Parent.FindFirst($Scope, $condition)
    if ($control -and (-not $Enabled -or $control.Current.IsEnabled)) { return $control }
    Start-Sleep -Milliseconds 200
  } while ((Get-Date) -lt $deadline)
  throw "Uninstall control '$Name' did not appear."
}

function Wait-UninstallExit($Process, $WindowProcess, [int]$ExpectedCode) {
  Assert ($Process.WaitForExit(30000)) "the calling uninstaller exited"
  Assert ($Process.ExitCode -eq $ExpectedCode) "the caller received exit code $ExpectedCode"
  Assert ($WindowProcess.WaitForExit(30000)) "the temporary uninstaller exited"
}

function Press-UninstallControl($Window, [string]$Name, $ControlType) {
  $scope = [System.Windows.Automation.TreeScope]::Descendants
  $control = Wait-UninstallControl $Window $Name $scope $ControlType -Enabled
  # WebView's action patterns may return without activating an HTML control.
  # Bring this uninstaller forward and send the native key to the focused control.
  [Microsoft.VisualBasic.Interaction]::AppActivate($Window.Current.ProcessId)
  $control.SetFocus()
  $deadline = (Get-Date).AddSeconds(3)
  while (-not $control.Current.HasKeyboardFocus -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 100
  }
  Assert $control.Current.HasKeyboardFocus "the '$Name' control has keyboard focus"
  [System.Windows.Forms.SendKeys]::SendWait(" ")
}

# MYLE Sensors stands in Program Files, for everybody on this PC: this must never touch one that is in use.
$sensorsFolder = Join-Path $env:ProgramFiles "MYLE Sensors"
function Test-Sensors { [bool](Get-Service -Name MyleSensors -ErrorAction SilentlyContinue) }
if (Test-Sensors) { throw "MYLE Sensors is on this PC, and the uninstall would take it away. Remove it in MYLE (Touch Dashboard) first." }

$registryEntries = @(
  @{ Name = "product"; Path = $productKey; NativePath = "HKEY_CURRENT_USER\Software\$publisher\MakeYourLifeEasier" }
  @{ Name = "uninstall"; Path = $uninstallKey; NativePath = "HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\MakeYourLifeEasier" }
)
New-Item -ItemType Directory -Path $backup -Force | Out-Null
$shortcutWasPresent = @{}
foreach ($name in $shortcutPaths.Keys) {
  $shortcutWasPresent[$name] = Test-Path -LiteralPath $shortcutPaths[$name]
  if ($shortcutWasPresent[$name]) {
    Copy-Item -LiteralPath $shortcutPaths[$name] -Destination (Join-Path $backup "$name.lnk") -Force
  }
}
$registryWasPresent = @{}
foreach ($entry in $registryEntries) {
  $registryWasPresent[$entry.Name] = Test-Path -LiteralPath $entry.Path
  if ($registryWasPresent[$entry.Name]) {
    $savedKey = Join-Path $backup "$($entry.Name).reg"
    & reg.exe export $entry.NativePath $savedKey /y | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Could not back up registry key $($entry.Path)" }
  }
}
$publisherWasPresent = Test-Path -LiteralPath $publisherKey
$uninstallProcesses = @()

try {
  # The installer writes shortcuts into the current user's real known folders.
  # Temporarily clear these exact names so the test can check a clean install
  # into $dir without colliding with the user's existing app or unrelated link.
  foreach ($path in $shortcutPaths.Values) {
    if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force }
  }
  if (Test-Path -LiteralPath $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }

  # A dead Start menu link under our name, as an earlier install leaves
  # behind: the setup must take the name over, not add a second entry.
  $dead = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcutPaths.StartMenu)
  $dead.TargetPath = Join-Path $dir "gone\$binary.exe"
  $dead.Save()

# Install
Assert ((Invoke-Silently $Setup @("/S", "/D=$dir")) -eq 0) "silent install exits 0"
foreach ($file in @("$binary.exe", "uninstall.exe", "myle-sensors.exe", "install.json")) {
  Assert (Test-Path (Join-Path $dir $file)) "installed $file"
}
foreach ($resource in $config.bundle.resources.PSObject.Properties) {
  Assert (Test-Path (Join-Path $dir $resource.Value)) "installed $($resource.Value)"
}
$entry = Get-ItemProperty $uninstallKey
Assert ($entry.DisplayVersion -eq $version) "Installed apps lists version $version"
Assert ($entry.DisplayName -eq "MYLE") "Installed apps displays MYLE"
Assert ($entry.UninstallString -like "*uninstall.exe*") "Installed apps knows the uninstaller"
Assert (-not $entry.PSObject.Properties["QuietUninstallString"]) "Installed apps offers interactive uninstall"
$shell = New-Object -ComObject WScript.Shell
$expectedExe = Join-Path $dir "$binary.exe"
function Assert-Shortcuts([string]$ExpectedTarget, [string[]]$Names) {
  foreach ($name in $Names) {
    $path = $shortcutPaths[$name]
    Assert (Test-Path -LiteralPath $path) "$name shortcut created"
    $link = $shell.CreateShortcut($path)
    Assert ($link.TargetPath -ieq $ExpectedTarget) "$name shortcut opens the installed app (found '$($link.TargetPath)')"
    $expectedArguments = if ($name -eq "Startup") { "--autostart" } else { "" }
    Assert ($link.Arguments -eq $expectedArguments) "$name shortcut has the expected arguments"
    $expectedIcon = Join-Path (Split-Path -Parent $ExpectedTarget) "MYLE.ico"
    Assert ($link.IconLocation -ieq "$expectedIcon,0") "$name shortcut uses the stable installed icon"
  }
}
# A new install: Desktop and Start menu; starting with Windows is opt-in.
Assert-Shortcuts $expectedExe @("Desktop", "StartMenu")
Assert (-not (Test-Path -LiteralPath $shortcutPaths.Startup)) "no Startup shortcut unless chosen"
$startMenuFallback = Join-Path ([Environment]::GetFolderPath("Programs")) "$($config.productName) - $publisher.lnk"
Assert (-not (Test-Path -LiteralPath $startMenuFallback)) "no second Start menu entry beside the replaced dead link"
$choices = Get-ItemProperty -LiteralPath $productKey
foreach ($name in @("DesktopShortcut", "StartMenuShortcut")) {
  Assert ($choices.$name -eq 2) "shortcut $name remembered as wanted and made"
}
Assert ($choices.StartupShortcut -eq 0) "starting with Windows remembered as off"
Assert ($choices.TaskbarShortcut -eq 1) "the default taskbar choice is remembered separately"
Assert ($choices.TaskbarPinPending -eq 1) "the taskbar request waits for the app and Windows confirmation"
# A completed/dismissed request must not clear the selected setup checkbox.
Set-ItemProperty -LiteralPath $productKey -Name TaskbarPinPending -Value 0 -Type DWord

# Turns one byte of a file around, and the second time back again. In its place: the setup hides everything but the programs
# a user opens, and Windows refuses to write a hidden file anew.
function Switch-Byte([string]$Path, [int]$At) {
  $file = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite)
  try {
    $file.Position = $At
    $byte = $file.ReadByte()
    $file.Position = $At
    $file.WriteByte($byte -bxor 0xFF)
  } finally { $file.Dispose() }
}

# MYLE Sensors goes into Program Files only if MYLE's certificate has signed it, and all of it is as it was signed.
# Only where Windows asks nobody, as on a CI runner: anywhere else the user would have to approve each step.
$sensorsInstalled = $false
if (([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
  $account = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
  $sensors = Join-Path $dir "myle-sensors.exe"
  $sensorsSigned = (Get-AuthenticodeSignature $sensors).Status -in @("Valid", "UnknownError")
  $asItCame = (Get-FileHash $sensors).Hash
  Switch-Byte $sensors 600
  Assert ((Get-FileHash $sensors).Hash -ne $asItCame) "one byte of MYLE Sensors is another"
  Assert ((Invoke-Silently $expectedExe @("--myle-sensors", "install", $account)) -eq 22) "a changed MYLE Sensors is refused"
  Switch-Byte $sensors 600
  Assert ((Get-FileHash $sensors).Hash -eq $asItCame) "and is as it came again"
  Assert (-not (Test-Sensors) -and -not (Test-Path -LiteralPath $sensorsFolder)) "nothing of it is left"
  Assert ((Invoke-Silently $expectedExe @("--myle-sensors", "install", $account)) -eq $(if ($sensorsSigned) { 0 } else { 22 })) "MYLE Sensors is installed only when it is signed (signed: $sensorsSigned)"
  $sensorsInstalled = Test-Sensors
  Assert ($sensorsInstalled -eq $sensorsSigned) "Windows knows MYLE Sensors: $sensorsInstalled"
  Assert ((Test-Path -LiteralPath $sensorsFolder) -eq $sensorsSigned) "and it stands in Program Files: $sensorsInstalled"
}

# The user switches "Start with Windows" on in Settings, which writes the
# same shortcut the setup does and records it as made (backend/src/startup.rs).
$link = $shell.CreateShortcut($shortcutPaths.Startup)
$link.TargetPath = $expectedExe
$link.Arguments = "--autostart"
$link.WorkingDirectory = $dir
$link.IconLocation = "$expectedExe,0"
$link.Description = $config.productName
$link.Save()
Set-ItemProperty -LiteralPath $productKey -Name StartupShortcut -Value 2 -Type DWord

# Simulate old links which retain our icon and working folder but have lost
# their executable target.
foreach ($name in @("StartMenu", "Startup")) {
  $link = $shell.CreateShortcut($shortcutPaths[$name])
  $link.TargetPath = ""
  $link.Save()
}
# A missing Desktop shortcut is repaired during the update.
Remove-Item -LiteralPath $shortcutPaths.Desktop

# Simulate an existing installation with the old executable name. The new
# setup must replace it with a working compatibility copy for the old updater.
$legacyExe = Join-Path $dir "MakeYourLifeEasier.exe"
[IO.File]::WriteAllBytes($legacyExe, [byte[]](1, 2, 3, 4))

# Update over it, as the in-app updater does (without relaunching)
Set-ItemProperty -LiteralPath $uninstallKey -Name QuietUninstallString -Value ('"{0}" /S' -f (Join-Path $dir "uninstall.exe"))
Assert ((Invoke-Silently $Setup @("/S", "/UPDATE")) -eq 0) "silent update exits 0"
Assert (-not (Get-ItemProperty $uninstallKey).PSObject.Properties["QuietUninstallString"]) "update removes the legacy quiet uninstall command"
Assert ((Get-FileHash $legacyExe).Hash -eq (Get-FileHash $expectedExe).Hash) "old executable launches the new build"
Assert ((Get-Content (Join-Path $dir "install.json") -Raw) -match '"MakeYourLifeEasier.exe"') "legacy executable is tracked for uninstall"
Assert (-not (Get-ChildItem $dir -Recurse -Filter "*.myle-*")) "no leftovers from the update"
Assert ((Test-Sensors) -eq $sensorsInstalled) "the update leaves MYLE Sensors as it was"
Assert-Shortcuts $expectedExe @("Desktop", "StartMenu", "Startup")
Assert ((Get-ItemProperty -LiteralPath $productKey).DesktopShortcut -eq 2) "the missing Desktop shortcut is repaired and remembered"
Assert ((Get-ItemProperty -LiteralPath $productKey).TaskbarShortcut -eq 1) "the update keeps the selected taskbar checkbox"
Assert ((Get-ItemProperty -LiteralPath $productKey).TaskbarPinPending -eq 0) "the update does not repeat a handled taskbar request"

# Explicitly disabled access/startup choices stay disabled after another update.
foreach ($name in @("DesktopShortcut", "StartMenuShortcut", "StartupShortcut", "TaskbarShortcut", "TaskbarPinPending")) {
  Set-ItemProperty -LiteralPath $productKey -Name $name -Value 0 -Type DWord
}
foreach ($path in $shortcutPaths.Values) { Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue }
Assert ((Invoke-Silently $Setup @("/S", "/UPDATE")) -eq 0) "an update with opted-out shortcuts exits 0"
foreach ($path in $shortcutPaths.Values) {
  Assert (-not (Test-Path -LiteralPath $path)) "an unchecked shortcut is not recreated on update"
}
Assert ((Get-ItemProperty -LiteralPath $productKey).TaskbarShortcut -eq 0) "the update keeps taskbar disabled"
Assert ((Get-ItemProperty -LiteralPath $productKey).TaskbarPinPending -eq 0) "the update does not queue a declined taskbar choice"

# Exercise external callers with legacy flags, then confirm a normal uninstall.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms
$rootElement = [System.Windows.Automation.AutomationElement]::RootElement
$children = [System.Windows.Automation.TreeScope]::Children
$descendants = [System.Windows.Automation.TreeScope]::Descendants
$windowType = [System.Windows.Automation.ControlType]::Window
$buttonType = [System.Windows.Automation.ControlType]::Button
$radioButtonType = [System.Windows.Automation.ControlType]::RadioButton
$uninstaller = Join-Path $dir "uninstall.exe"
$keepFile = Join-Path $dir "data\smoke-settings.txt"
New-Item -ItemType Directory -Path (Split-Path -Parent $keepFile) -Force | Out-Null
Set-Content -LiteralPath $keepFile -Value "keep these settings"

$cancelled = Start-Process -FilePath $uninstaller -ArgumentList @("/S", "/P", "/PURGE") -PassThru
$uninstallProcesses += $cancelled
$window = Wait-UninstallControl $rootElement "Uninstall MYLE" $children $windowType
$copy = [Diagnostics.Process]::GetProcessById($window.Current.ProcessId)
$uninstallProcesses += $copy
$confirm = Wait-UninstallControl $window "Uninstall" $descendants $buttonType
Assert (-not $confirm.Current.IsEnabled) "legacy flags still require a data choice"
Press-UninstallControl $window "Cancel" $buttonType
Wait-UninstallExit $cancelled $copy 2
Assert (Test-Path -LiteralPath $expectedExe) "cancelling leaves the application installed"
Assert (Test-Path -LiteralPath $uninstallKey) "cancelling leaves the Installed apps entry"

$confirmed = Start-Process -FilePath $uninstaller -PassThru
$uninstallProcesses += $confirmed
$window = Wait-UninstallControl $rootElement "Uninstall MYLE" $children $windowType
$copy = [Diagnostics.Process]::GetProcessById($window.Current.ProcessId)
$uninstallProcesses += $copy
Press-UninstallControl $window "Keep them" $radioButtonType
Press-UninstallControl $window "Uninstall" $buttonType
Press-UninstallControl $window "Finish" $buttonType
Wait-UninstallExit $confirmed $copy 0
Assert (-not (Test-Path $uninstallKey)) "Installed apps entry removed"
Assert (-not (Test-Sensors) -and -not (Test-Path -LiteralPath $sensorsFolder)) "MYLE Sensors went with it"
foreach ($name in $shortcutPaths.Keys) {
  Assert (-not (Test-Path -LiteralPath $shortcutPaths[$name])) "$name shortcut removed"
}
Assert (Test-Path -LiteralPath $keepFile) "the selected keep-data choice preserves settings"
Assert ((Get-Content -LiteralPath $keepFile -Raw).Trim() -eq "keep these settings") "saved settings remain intact"
$left = @(Get-ChildItem -LiteralPath $dir -Force | Where-Object Name -ne "data")
Assert ($left.Count -eq 0) "only the kept data folder remains (found $(@($left | ForEach-Object Name) -join ', '))"
Write-Host "Setup smoke test passed."
}
finally {
  # Restore the caller's shortcuts and registry entries if any assertion fails.
  foreach ($process in $uninstallProcesses) {
    try {
      if (-not $process.HasExited) {
        $process.Kill()
        $process.WaitForExit()
      }
    } catch {
      Write-Warning "Could not stop the test uninstaller: $_"
    }
  }
  $restoreErrors = [System.Collections.Generic.List[string]]::new()
  if (Test-Path -LiteralPath $dir) {
    Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
  }
  foreach ($name in $shortcutPaths.Keys) {
    $path = $shortcutPaths[$name]
    $savedLink = Join-Path $backup "$name.lnk"
    try {
      # Remove only the shortcut created by this test before restoring the
      # original bytes. This also restores unrelated same-named shortcuts.
      if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force }
      if ($shortcutWasPresent[$name]) {
        Copy-Item -LiteralPath $savedLink -Destination $path -Force
      }
    } catch {
      $restoreErrors.Add("$name shortcut: $_")
      Write-Warning "Could not restore $name shortcut from $savedLink`: $_"
    }
  }
  foreach ($entry in $registryEntries) {
    if (Test-Path -LiteralPath $entry.Path) {
      Remove-Item -LiteralPath $entry.Path -Recurse -Force
    }
    if ($registryWasPresent[$entry.Name]) {
      $savedKey = Join-Path $backup "$($entry.Name).reg"
      & reg.exe import $savedKey | Out-Null
      if ($LASTEXITCODE -ne 0) { throw "Could not restore registry key $($entry.Path)" }
    }
  }
  if ($publisherWasPresent -and -not (Test-Path -LiteralPath $publisherKey)) {
    New-Item -Path $publisherKey -Force | Out-Null
  } elseif (-not $publisherWasPresent -and (Test-Path -LiteralPath $publisherKey)) {
    $publisherItem = Get-Item -LiteralPath $publisherKey
    $publisherChildren = $publisherItem.GetSubKeyNames()
    $publisherValues = $publisherItem.GetValueNames()
    if ($publisherChildren.Length -eq 0 -and $publisherValues.Length -eq 0) {
      Remove-Item -LiteralPath $publisherKey -Force
    }
  }
  if ($restoreErrors.Count -eq 0) {
    Remove-Item -LiteralPath $backup -Recurse -Force -ErrorAction SilentlyContinue
  } else {
    Write-Warning "Restore files are being kept at $backup. $($restoreErrors -join '; ')"
  }
}
