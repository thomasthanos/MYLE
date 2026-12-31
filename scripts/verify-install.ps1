<#
.SYNOPSIS
  Checks that MYLE is installed (or fully removed) at the expected locations.

.EXAMPLE
  ./scripts/verify-install.ps1              # after running the setup
  ./scripts/verify-install.ps1 -Removed     # after uninstalling, data removed

.EXAMPLE
  # After uninstalling and choosing "Keep them": the settings
  # stay, everything Windows remembered about the program must still be gone.
  ./scripts/verify-install.ps1 -Removed -KeptData
#>
param([switch]$Removed, [switch]$KeptData)

$installDir = Join-Path $env:LOCALAPPDATA "ThomasThanos\MakeYourLifeEasier"
$exe = Join-Path $installDir "MYLE.exe"
$shortcuts = [ordered]@{
  "Desktop"    = Join-Path ([Environment]::GetFolderPath("Desktop")) "MYLE.lnk"
  "Start Menu" = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\MYLE.lnk"
  "Startup"    = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Startup\MYLE.lnk"
}
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MakeYourLifeEasier"
$publisherKey = "HKCU:\Software\ThomasThanos"
$nativeHosts = @(
  "HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.thomasthanos.myle"
  "HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\com.thomasthanos.myle"
  "HKCU:\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.thomasthanos.myle"
  "HKCU:\Software\Chromium\NativeMessagingHosts\com.thomasthanos.myle"
  "HKCU:\Software\Mozilla\NativeMessagingHosts\com.thomasthanos.myle"
)

$failures = 0
function Check([string]$label, [bool]$present, [string]$detail = "") {
  $ok = if ($Removed) { -not $present } else { $present }
  $state = if ($present) { "present" } else { "absent" }
  $mark = if ($ok) { "OK  " } else { "FAIL" }
  Write-Host ("[{0}] {1,-18} {2,-8} {3}" -f $mark, $label, $state, $detail)
  if (-not $ok) { $script:failures++ }
}

# What the uninstaller must always remove, whether or not the data was kept:
# the program itself, its shortcuts, its registrations.
function CheckGone([string]$label, [bool]$present, [string]$detail = "") {
  $mark = if ($present) { "FAIL" } else { "OK  " }
  $state = if ($present) { "present" } else { "absent" }
  Write-Host ("[{0}] {1,-18} {2,-8} {3}" -f $mark, $label, $state, $detail)
  if ($present) { $script:failures++ }
}

# The opposite: gone is wrong, because the user asked for it to stay.
function CheckKept([string]$label, [bool]$present, [string]$detail = "") {
  $mark = if ($present) { "OK  " } else { "FAIL" }
  $state = if ($present) { "present" } else { "absent" }
  Write-Host ("[{0}] {1,-18} {2,-8} {3}" -f $mark, $label, $state, $detail)
  if (-not $present) { $script:failures++ }
}

if ($Removed -and $KeptData) {
  # The settings stay, so the folder does. The programs in it must not.
  CheckGone "App executable" (Test-Path $exe) $exe
  CheckGone "Uninstaller" (Test-Path (Join-Path $installDir "uninstall.exe")) ""
  CheckKept "Kept data" (Test-Path (Join-Path $installDir "data")) (Join-Path $installDir "data")
} else {
  Check "Program" (Test-Path $exe) $exe
}

$shell = New-Object -ComObject WScript.Shell
foreach ($name in $shortcuts.Keys) {
  $path = $shortcuts[$name]
  $present = Test-Path $path
  $detail = $path
  if ($present) {
    $link = $shell.CreateShortcut($path)
    $detail = "-> $($link.TargetPath) $($link.Arguments)".Trim()
    # A link with no target is the shape an older build wrote and the app
    # repairs itself (`shell::legacy_managed_link`): worth saying, not a
    # failure on its own.
    if (-not $Removed -and $link.TargetPath -and $link.TargetPath -ne $exe) {
      Write-Host "       shortcut target is not $exe"
      $failures++
    } elseif (-not $Removed -and -not $link.TargetPath) {
      Write-Host "       shortcut has no target (the app repairs this)"
    }
  }
  # Starting with Windows is opt-in: only checked when there, or after uninstall.
  if ($name -eq "Startup" -and -not $present -and -not $Removed) {
    Write-Host ("[OK  ] {0,-18} {1,-8} {2}" -f $name, "absent", "(not chosen)")
    continue
  }
  Check $name $present $detail
}

$key = Get-ItemProperty $uninstallKey -ErrorAction SilentlyContinue
$detail = if ($key) { "$($key.DisplayName) $($key.DisplayVersion) ($($key.Publisher))" } else { $uninstallKey }
Check "Uninstall key" ($null -ne $key) $detail

if (-not $Removed) {
  if ($failures) {
    Write-Host "`n$failures check(s) failed." -ForegroundColor Red
    exit 1
  }
  Write-Host "`nAll checks passed." -ForegroundColor Green
  exit 0
}

# The leftovers an uninstall leaves when it stops at files and the uninstall
# entry: the registrations the app made, what Windows remembered about it, and
# the folders nothing else uses.
Write-Host ""
CheckGone "Publisher key" (Test-Path $publisherKey) $publisherKey
CheckGone "myle: links" (Test-Path "HKCU:\Software\Classes\myle") "HKCU:\Software\Classes\myle"

# The Touch Dashboard's service: approved once by an administrator, and taken away by one.
$sensorsFolder = Join-Path $env:ProgramFiles "MYLE Sensors"
CheckGone "MYLE Sensors" ([bool](Get-Service -Name MyleSensors -ErrorAction SilentlyContinue) -or (Test-Path -LiteralPath $sensorsFolder)) $sensorsFolder

$hostLeft = @($nativeHosts | Where-Object { Test-Path $_ })
CheckGone "Native hosts" ($hostLeft.Count -gt 0) ($hostLeft -join "; ")

$appPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths\MYLE.exe"
CheckGone "App Paths" (Test-Path $appPath) $appPath

# MuiCache: the shell's friendly-name cache, keyed by the program's full path.
$mui = "HKCU:\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache"
$muiLeft = @()
if (Test-Path $mui) {
  $muiLeft = @((Get-ItemProperty $mui).PSObject.Properties |
    Where-Object { $_.Name -like "$installDir*" } | Select-Object -ExpandProperty Name)
}
CheckGone "MuiCache" ($muiLeft.Count -gt 0) ($muiLeft -join "; ")

# The compatibility assistant's record of a program that ran, and the
# compatibility layers (both are value names = the program's full path).
$compatLeft = @()
foreach ($sub in @("Layers", "Compatibility Assistant\Store", "Compatibility Assistant\Persisted")) {
  $path = "HKCU:\Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\$sub"
  if (Test-Path $path) {
    $compatLeft += @((Get-ItemProperty $path).PSObject.Properties |
      Where-Object { $_.Name -like "$installDir*" } | Select-Object -ExpandProperty Name)
  }
}
CheckGone "AppCompatFlags" ($compatLeft.Count -gt 0) ($compatLeft -join "; ")

# The per-application launch counters, one value per exe path or AppUserModelID
# under each activity (`AppLaunch`, `AppSwitched`, `AppBadgeUpdated`, …).
$fuLeft = @()
$fuRoot = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage"
if (Test-Path $fuRoot) {
  foreach ($activity in Get-ChildItem $fuRoot) {
    $fuLeft += @((Get-ItemProperty $activity.PSPath).PSObject.Properties |
      Where-Object { $_.Name -like "*$installDir*" -or $_.Name -like "*com.thomasthanos.makeyourlifeeasier*" } |
      Select-Object -ExpandProperty Name)
  }
}
CheckGone "FeatureUsage" ($fuLeft.Count -gt 0) ($fuLeft -join "; ")

# UserAssist: ROT13-encoded paths, one per started program.
function Unrot13([string]$s) {
  -join ($s.ToCharArray() | ForEach-Object {
    $c = [int][char]$_
    if ($_ -match '[a-mA-M]') { [char]($c + 13) }
    elseif ($_ -match '[n-zN-Z]') { [char]($c - 13) }
    else { $_ }
  })
}
$uaLeft = @()
$uaRoot = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist"
if (Test-Path $uaRoot) {
  foreach ($guid in Get-ChildItem $uaRoot) {
    $count = Join-Path $guid.PSPath "Count"
    if (Test-Path $count) {
      $uaLeft += @((Get-ItemProperty $count).PSObject.Properties |
        Where-Object { (Unrot13 $_.Name) -like "*$installDir*" -or (Unrot13 $_.Name) -like "*com.thomasthanos.makeyourlifeeasier*" } |
        Select-Object -ExpandProperty Name)
    }
  }
}
CheckGone "UserAssist" ($uaLeft.Count -gt 0) ($uaLeft -join "; ")

# The Start menu's memory of the startup shortcut, named after the .lnk.
$saPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder"
$saLeft = @()
if (Test-Path $saPath) {
  $saLeft = @((Get-ItemProperty $saPath).PSObject.Properties |
    Where-Object { $_.Name -like "MYLE*" -or $_.Name -like "Make Your Life Easier*" } |
    Select-Object -ExpandProperty Name)
}
CheckGone "StartupApproved" ($saLeft.Count -gt 0) ($saLeft -join "; ")

# Anything still starting the program with Windows.
$runLeft = @()
foreach ($sub in @("Run", "RunOnce")) {
  $path = "HKCU:\Software\Microsoft\Windows\CurrentVersion\$sub"
  if (Test-Path $path) {
    $runLeft += @((Get-ItemProperty $path).PSObject.Properties |
      Where-Object { $_.Value -is [string] -and $_.Value -like "*$installDir*" } |
      Select-Object -ExpandProperty Name)
  }
}
CheckGone "Run entries" ($runLeft.Count -gt 0) ($runLeft -join "; ")

# A taskbar pin is a shortcut file in the profile, separate from the three above.
$pinDir = Join-Path $env:APPDATA "Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"
$pinsLeft = @()
if (Test-Path $pinDir) {
  foreach ($pin in Get-ChildItem $pinDir -Filter *.lnk -ErrorAction SilentlyContinue) {
    $target = $shell.CreateShortcut($pin.FullName).TargetPath
    if ($target -like "*$installDir*" -or $target -eq $exe) { $pinsLeft += $pin.Name }
  }
}
CheckGone "Taskbar pins" ($pinsLeft.Count -gt 0) ($pinsLeft -join "; ")

# Jump lists: one .customDestinations-ms / .automaticDestinations-ms per app,
# named by a hash but holding the program's path as UTF-16LE inside.
function ContainsUtf16([byte[]]$bytes, [string]$needle) {
  $n = [System.Text.Encoding]::Unicode.GetBytes($needle)
  if ($n.Length -eq 0 -or $bytes.Length -lt $n.Length) { return $false }
  for ($i = 0; $i -le $bytes.Length - $n.Length; $i++) {
    $match = $true
    for ($j = 0; $j -lt $n.Length; $j++) {
      if ($bytes[$i + $j] -ne $n[$j]) { $match = $false; break }
    }
    if ($match) { return $true }
  }
  return $false
}
$jumpLeft = @()
$recent = Join-Path $env:APPDATA "Microsoft\Windows\Recent"
foreach ($sub in @("CustomDestinations", "AutomaticDestinations")) {
  $dir = Join-Path $recent $sub
  if (-not (Test-Path $dir)) { continue }
  foreach ($f in Get-ChildItem $dir -File -ErrorAction SilentlyContinue) {
    if ($f.Name -notmatch '(?i)destinations-ms$') { continue }
    try {
      $bytes = [System.IO.File]::ReadAllBytes($f.FullName)
      if ((ContainsUtf16 $bytes $installDir) -or (ContainsUtf16 $bytes "\ThomasThanos\MakeYourLifeEasier\")) {
        $jumpLeft += "$sub\$($f.Name)"
      }
    } catch {}
  }
}
CheckGone "Jump lists" ($jumpLeft.Count -gt 0) ($jumpLeft -join "; ")

if (-not $KeptData) {
  $dataFolders = [ordered]@{
    "Local data"  = Join-Path $env:LOCALAPPDATA "ThomasThanos"
    "Roaming data" = Join-Path $env:APPDATA "ThomasThanos"
    "Old local"   = Join-Path $env:LOCALAPPDATA "MakeYourLifeEasier"
    "Temp staging" = Join-Path $env:TEMP "MakeYourLifeEasier"
  }
  foreach ($name in $dataFolders.Keys) {
    CheckGone $name (Test-Path $dataFolders[$name]) $dataFolders[$name]
  }
}

if ($failures) {
  Write-Host "`n$failures check(s) failed." -ForegroundColor Red
  exit 1
}
Write-Host "`nAll checks passed." -ForegroundColor Green
