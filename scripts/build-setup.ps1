<#
.SYNOPSIS
  Builds the ready-to-ship setup: the app, its uninstaller, and the setup
  that carries both (backend/installer).

.DESCRIPTION
  1. the app's release exe (Tauri, no bundle) and the pinned Game Saves files
  2. the setup window's page, uninstall.exe and myle-sensors.exe (backend/sensors)
  3. the install folder, staged exactly as it lands on a PC
     (bundle.resources in backend/tauri.conf.json says where each file goes)
  4. that folder packed into one XZ payload, then setup.exe built around it

  Output: backend/target/release/bundle/setup/<mainBinaryName>.exe (MYLE.exe).
  release.yml gives the published copy its versioned name.

  The app, the uninstaller, MYLE Sensors and the setup are signed when
  MYLE_SIGN_PFX is set (a local build); see scripts/sign.ps1.

.PARAMETER Phase
  all       everything, in order (the default)
  binaries  steps 1 and 2: the app, the uninstaller and MYLE Sensors
  setup     steps 3 and 4: the payload and the setup around it
  release.yml runs the two halves with no certificate in the environment and
  signs in steps of its own in between, so no build tool can read it.

.PARAMETER Fast
  Uses the incremental Cargo profile and XZ preset 3 for local installer tests.
  Output: backend/target/fast/bundle/setup/MYLE.exe.
#>
[CmdletBinding()]
param(
  [ValidateSet("all", "binaries", "setup")]
  [string]$Phase = "all",
  [switch]$Fast
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$tauriDir = Join-Path $root "backend"
$manifest = Join-Path $tauriDir "Cargo.toml"
$targetDir = Join-Path $tauriDir "target"
$buildProfile = "release"
$workFolder = "setup"
$tauriArgs = @("--no-bundle")
$packArgs = @()
if ($Fast) {
  $buildProfile = "fast"
  $workFolder = "setup-fast"
  $tauriArgs += @("--", "--profile", $buildProfile)
  $packArgs += "--fast"
}
$binaries = Join-Path $targetDir $buildProfile
$totalTime = [System.Diagnostics.Stopwatch]::StartNew()

function Invoke-Step([string]$Title, [scriptblock]$Command) {
  Write-Host "==> $Title"
  $stepTime = [System.Diagnostics.Stopwatch]::StartNew()
  & $Command
  if ($LASTEXITCODE -ne 0) { throw "$Title failed (exit code $LASTEXITCODE)" }
  Write-Host ("    {0} in {1:N1}s" -f $Title, $stepTime.Elapsed.TotalSeconds)
}

function Set-Signature([string]$Path) {
  if ($env:MYLE_SIGN_PFX) {
    & (Join-Path $PSScriptRoot "sign.ps1") -Path $Path
  } else {
    Write-Host "Not signed (MYLE_SIGN_PFX is not set): $Path"
  }
}

$version = (Get-Content (Join-Path $root "package.json") -Raw | ConvertFrom-Json).version
$config = Get-Content (Join-Path $tauriDir "tauri.conf.json") -Raw | ConvertFrom-Json
$binary = $config.mainBinaryName

Push-Location $root
try {
  $appExe = Join-Path $binaries "$binary.exe"
  $uninstaller = Join-Path $binaries "uninstall.exe"
  $sensors = Join-Path $binaries "myle-sensors.exe"
  $packer = Join-Path $binaries "myle-pack.exe"
  if ($Phase -ne "setup") {
    # 1. The app. Tauri's build hook prepares and verifies the bundled resources.
    Invoke-Step "App $version ($buildProfile)" { npx tauri build @tauriArgs }
    Set-Signature $appExe

    # 2. The uninstaller, and the service that MYLE puts in its place once the user
    # approves it (backend/src/touch_dashboard/sensors.rs). The setup carries both.
    Invoke-Step "Setup window" { npx vite build --mode setup }
    Invoke-Step "Uninstaller and MYLE Sensors" {
      cargo build --profile $buildProfile --locked --manifest-path $manifest -p myle-setup -p myle-sensors --bin uninstall --bin myle-pack --bin myle-sensors
    }
    Set-Signature $uninstaller
    Set-Signature $sensors
  }
  if ($Phase -eq "binaries") {
    Write-Host "==> Built: $appExe, $uninstaller, $sensors"
    return
  }
  foreach ($built in @($appExe, $uninstaller, $sensors, $packer)) {
    if (-not (Test-Path -LiteralPath $built)) { throw "Missing ${built}: run the binaries phase first." }
  }

  # 3. The install folder, as it will look on the user's PC.
  $work = Join-Path $targetDir $workFolder
  $stage = Join-Path $work "payload"
  if (Test-Path -LiteralPath $stage) {
    foreach ($directory in @($targetDir, $work, $stage)) {
      if ((Get-Item -LiteralPath $directory -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "Cannot replace the staging folder through a reparse point: $directory"
      }
    }
    Remove-Item -LiteralPath (Resolve-Path -LiteralPath $stage).Path -Recurse -Force
  }
  New-Item -ItemType Directory -Force $stage | Out-Null
  Copy-Item $appExe (Join-Path $stage "$binary.exe")
  Copy-Item $uninstaller (Join-Path $stage "uninstall.exe")
  Copy-Item $sensors (Join-Path $stage "myle-sensors.exe")
  foreach ($resource in $config.bundle.resources.PSObject.Properties) {
    $source = Join-Path $tauriDir $resource.Name
    $target = Join-Path $stage $resource.Value
    if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
      throw "Bundled resource missing: $source"
    }
    New-Item -ItemType Directory -Force (Split-Path -Parent $target) | Out-Null
    Copy-Item -LiteralPath $source $target
  }

  # 4. Pack it and build the setup around it.
  $payload = Join-Path $work "payload.xz"
  Invoke-Step "XZ payload" { & $packer $stage $version $payload @packArgs }
  $env:MYLE_PAYLOAD = $payload
  try {
    Invoke-Step "Setup" {
      cargo build --profile $buildProfile --locked --manifest-path $manifest -p myle-setup --bin setup
    }
  } finally {
    Remove-Item Env:MYLE_PAYLOAD -ErrorAction SilentlyContinue
  }

  $out = Join-Path $binaries "bundle\setup"
  # Only this build's setup in there, under the product's plain name.
  if (Test-Path $out) {
    try {
      Remove-Item (Join-Path $out "*.exe") -Force -ErrorAction Stop
    } catch {
      throw "The previous setup in $out is still open. Close it and build again."
    }
  }
  New-Item -ItemType Directory -Force $out | Out-Null
  $setup = Join-Path $out "$binary.exe"
  Copy-Item (Join-Path $binaries "setup.exe") $setup -Force
  if (-not $Fast) {
    Remove-Item -LiteralPath (Join-Path $binaries "setup.exe"), $uninstaller, $packer, (Join-Path $binaries "myle_pack.exe") -Force -ErrorAction SilentlyContinue
  }
  Set-Signature $setup
  $size = [math]::Round((Get-Item $setup).Length / 1MB, 1)
  Write-Host ("==> Done: {0} ({1} MB) in {2:N1}s" -f $setup, $size, $totalTime.Elapsed.TotalSeconds)
} finally {
  Pop-Location
}
