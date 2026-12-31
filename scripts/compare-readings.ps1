<#
.SYNOPSIS
  Holds the Touch Dashboard's readings against tools that are known to be right.

.DESCRIPTION
  For a minute, once a second, reads the PC in MYLE's way (backend/sensors) and
  at the same time with nvidia-smi and Windows' own counters. Each of their
  values is held against MYLE's of the same moment: it shows the mean of both,
  and how far a usual pair was apart. A reading that is further off than
  docs/plans/touch-dashboard.md allows ends it with 1.

  Run it once while the PC rests, and once while it works: in a game, say.

  Temperatures of drives need an administrator on the other side of the
  comparison: without one they are only shown.

.PARAMETER Seconds
  How long. A minute gives 60 pairs.

.EXAMPLE
  ./scripts/compare-readings.ps1
#>
[CmdletBinding()]
param([ValidateRange(5, 600)][int]$Seconds = 60)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$work = Join-Path ([IO.Path]::GetTempPath()) "myle-readings-$PID"
$GB = 1GB

function Get-Mean([double[]]$Values) { ($Values | Measure-Object -Average).Average }
function Get-Median([double[]]$Values) { $sorted = @($Values | Sort-Object); $sorted[[int][Math]::Floor(($sorted.Count - 1) / 2)] }

# --- Both sides, over the same minute ---
& cargo build --quiet --manifest-path (Join-Path $root "backend/Cargo.toml") --locked --package myle-sensors --example readings
if ($LASTEXITCODE) { throw "The readings did not build." }
New-Item -ItemType Directory $work | Out-Null
try {
  # Windows' counters are slow to begin: once for nothing.
  $paths = @(
    '\Processor Information(_Total)\% Processor Time'
    '\Processor Information(_Total)\% Processor Performance'
    '\Energy Meter(*)\Power'
    '\Memory\Available Bytes'
    '\Memory\Modified Page List Bytes'
    '\PhysicalDisk(*)\% Idle Time'
    '\PhysicalDisk(*)\Disk Read Bytes/sec'
    '\PhysicalDisk(*)\Disk Write Bytes/sec'
    '\Network Interface(*)\Bytes Received/sec'
    '\Network Interface(*)\Bytes Sent/sec'
  )
  Get-Counter $paths -MaxSamples 1 | Out-Null
  $running = @(Start-Process (Join-Path $root "backend/target/debug/examples/readings.exe") $Seconds -NoNewWindow -PassThru -RedirectStandardOutput "$work/myle.txt" -RedirectStandardError "$work/costs.txt")
  $smi = Join-Path $env:SystemRoot "System32\nvidia-smi.exe"
  $fields = "timestamp", "utilization.gpu", "temperature.gpu", "power.draw", "clocks.gr", "memory.used", "memory.total"
  if (Test-Path $smi) {
    $running += Start-Process $smi "--id=0", "--query-gpu=$($fields -join ',')", "--format=csv,noheader,nounits", "--loop-ms=1000" -NoNewWindow -PassThru -RedirectStandardOutput "$work/nvidia.txt"
  }
  # What is used changes while this runs: the first look on both sides is at the same moment.
  Start-Sleep -Milliseconds 200
  $space = @{}
  [IO.DriveInfo]::GetDrives() | Where-Object IsReady | ForEach-Object { $space[$_.Name.TrimEnd("\")] = ($_.TotalSize - $_.TotalFreeSpace) / $GB }
  $counters = @(Get-Counter $paths -SampleInterval 1 -MaxSamples $Seconds)
  $running[0].WaitForExit()
  if ($running.Count -gt 1) { $running[1].Kill(); $running[1].WaitForExit() }

  $ours = @(Get-Content "$work/myle.txt" | ForEach-Object { $_ | ConvertFrom-Json })
  $nvidia = @(if (Test-Path "$work/nvidia.txt") { Get-Content "$work/nvidia.txt" | Where-Object { $_ -match "^\d" } })
  Get-Content "$work/costs.txt"
} finally {
  Remove-Item $work -Recurse -Force
}

# --- One reading of each side: values with their time, in milliseconds ---
function ConvertTo-Moment([datetime]$When) { ([DateTimeOffset]$When).ToUnixTimeMilliseconds() }
function Get-Ours([scriptblock]$Which, [string]$Metric, [double]$Unit = 1) {
  foreach ($line in $ours) {
    foreach ($device in @($line.devices | Where-Object $Which | Select-Object -First 1)) {
      $reading = $device.readings.PSObject.Properties[$Metric]
      if ($reading -and $reading.Value.PSObject.Properties["value"]) { [pscustomobject]@{ At = $line.at; Value = $reading.Value.value / $Unit } }
    }
  }
}
function Get-Theirs([string]$Path, [scriptblock]$Convert = { $_ }) {
  foreach ($sample in $counters) {
    $found = $sample.CounterSamples | Where-Object { $_.Path -like "*$Path" } | Select-Object -First 1
    if ($found) { [pscustomobject]@{ At = ConvertTo-Moment $sample.Timestamp; Value = $found.CookedValue | ForEach-Object $Convert } }
  }
}
function Get-Nvidia([string]$Field, [double]$Unit = 1) {
  foreach ($line in $nvidia) {
    $values = $line -split ", "
    $when = [datetime]::ParseExact($values[0], "yyyy/MM/dd HH:mm:ss.fff", [cultureinfo]::InvariantCulture)
    [pscustomobject]@{ At = ConvertTo-Moment $when; Value = [double]::Parse($values[$fields.IndexOf($Field)], [cultureinfo]::InvariantCulture) / $Unit }
  }
}

$failed = 0
$table = [Collections.Generic.List[object]]::new()
# `$Share` is allowed as a part of the reference, where a fixed number would say little.
# `$Rate`: what was moved in a second. The two sides do not begin at the same instant, so the busiest second may fall on one side only.
function Compare-Reading([string]$What, $Mine, $Theirs, [double]$Allowed, [double]$Share = 0, [string]$Format = "0.0", [switch]$Rate) {
  $Mine = @($Mine | Where-Object { $_ }); $Theirs = @($Theirs | Where-Object { $_ })
  $row = [ordered]@{ Reading = $What; MYLE = "-"; Reference = "-"; Apart = ""; Pairs = ""; Allowed = ""; Result = "not compared" }
  if ($Mine) { $row.MYLE = (Get-Mean $Mine.Value).ToString($Format) }
  if ($Mine -and $Theirs) {
    $pairs = foreach ($one in $Theirs) {
      $near = $Mine | Sort-Object { [Math]::Abs($_.At - $one.At) } | Select-Object -First 1
      [pscustomobject]@{ Mine = $near.Value; Theirs = $one.Value; Apart = [Math]::Abs($near.Value - $one.Value) }
    }
    $reference = Get-Mean $pairs.Theirs
    $apart = (Get-Mean $pairs.Mine) - $reference
    $limit = [Math]::Max($Allowed, $Share * [Math]::Abs($reference))
    if ($Rate) { $limit += ($pairs.Theirs | Measure-Object -Maximum).Maximum / @($pairs).Count }
    $good = [Math]::Abs($apart) -le $limit
    if (-not $good) { $script:failed++ }
    $row.MYLE = (Get-Mean $pairs.Mine).ToString($Format); $row.Reference = $reference.ToString($Format)
    $row.Apart = $apart.ToString($Format); $row.Pairs = (Get-Median $pairs.Apart).ToString($Format); $row.Allowed = $limit.ToString($Format)
    $row.Result = if ($good) { "ok" } else { "TOO FAR" }
  }
  $table.Add([pscustomobject]$row)
}

$cpu = { $_.kind -eq "cpu" }; $memory = { $_.kind -eq "memory" }; $gpu = { $_.kind -eq "gpu" -and $_.main }
$base = (Get-CimInstance Win32_Processor | Select-Object -First 1).MaxClockSpeed
$installed = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory

Compare-Reading "CPU load, %" (Get-Ours $cpu "load") (Get-Theirs "(_Total)\% Processor Time") 3
Compare-Reading "CPU speed, GHz" (Get-Ours $cpu "clock" 1000) (Get-Theirs "\% Processor Performance" { $_ * $base / 100000 }) 0 0.1 "0.00"
Compare-Reading "CPU power, W" (Get-Ours $cpu "power") (Get-Theirs "_pkg)\Power" { $_ / 1000 }) 2 0.05
# As Task Manager counts it: what waits to be written to the disk is not in use.
$used = foreach ($sample in $counters) {
  $free = ($sample.CounterSamples | Where-Object { $_.Path -like "*\Available Bytes" -or $_.Path -like "*\Modified Page List Bytes" } | Measure-Object CookedValue -Sum).Sum
  [pscustomobject]@{ At = ConvertTo-Moment $sample.Timestamp; Value = ($installed - $free) / $GB }
}
Compare-Reading "Memory in use, GB" (Get-Ours $memory "used" $GB) $used 0.2 0 "0.00"
if ($nvidia) {
  Compare-Reading "GPU load, %" (Get-Ours $gpu "load") (Get-Nvidia "utilization.gpu") 3
  Compare-Reading "GPU temperature, C" (Get-Ours $gpu "temperature") (Get-Nvidia "temperature.gpu") 1
  Compare-Reading "GPU power, W" (Get-Ours $gpu "power") (Get-Nvidia "power.draw") 2 0.03
  Compare-Reading "GPU speed, GHz" (Get-Ours $gpu "clock" 1000) (Get-Nvidia "clocks.gr" 1000) 0.05 0.05 "0.00"
  Compare-Reading "GPU memory in use, GB" (Get-Ours $gpu "used" $GB) (Get-Nvidia "memory.used" 1024) 0.2 0 "0.00"
}

$health = @{}
try { Get-PhysicalDisk | ForEach-Object { $health[$_.FriendlyName] = ($_ | Get-StorageReliabilityCounter).Temperature } } catch { Write-Verbose "Drive temperatures need an administrator." }
foreach ($drive in $ours[-1].devices | Where-Object kind -EQ "disk") {
  $this = { $_.id -eq $drive.id }.GetNewClosure()
  $letters = if ($drive.PSObject.Properties["detail"]) { $drive.detail } else { "" }
  # Windows' counter has the letters in its name, "3 E: A:". A drive without any is left out: nothing says which it is.
  if ($letters) {
    $name = $counters[0].CounterSamples | Where-Object {
      $_.Path -like "*\physicaldisk(*)\% idle time" -and ((@($_.InstanceName -split " " -like "*:") | Sort-Object) -join " ") -eq $letters
    } | Select-Object -First 1 -ExpandProperty InstanceName
    if ($name) {
      Compare-Reading "$letters busy, %" (Get-Ours $this "load") (Get-Theirs "($name)\% Idle Time" { [Math]::Max(0, 100 - $_) }) 3
      Compare-Reading "$letters read, MB/s" (Get-Ours $this "read" 1MB) (Get-Theirs "($name)\Disk Read Bytes/sec" { $_ / 1MB }) 0.2 0.1 "0.00" -Rate
      Compare-Reading "$letters written, MB/s" (Get-Ours $this "write" 1MB) (Get-Theirs "($name)\Disk Write Bytes/sec" { $_ / 1MB }) 0.2 0.1 "0.00" -Rate
    }
  }
  $theirs = if ($health[$drive.name]) { [pscustomobject]@{ At = $ours[-1].at; Value = $health[$drive.name] } }
  Compare-Reading "$($drive.name), C" (Get-Ours $this "temperature") $theirs 1
}
foreach ($volume in $ours[-1].devices | Where-Object kind -EQ "volume") {
  Compare-Reading "$($volume.name) used, GB" (Get-Ours { $_.id -eq $volume.id }.GetNewClosure() "used" $GB) ([pscustomobject]@{ At = $ours[0].at; Value = $space[$volume.name] }) 0.5
}
foreach ($card in $ours[-1].devices | Where-Object { $_.kind -eq "network" -and $_.main }) {
  $this = { $_.id -eq $card.id }.GetNewClosure()
  $name = (Get-NetAdapter -Name $card.name).InterfaceDescription -replace "\(", "[" -replace "\)", "]" -replace "[#/]", "_"
  $escaped = [Management.Automation.WildcardPattern]::Escape($name)
  Compare-Reading "$($card.name) down, MB/s" (Get-Ours $this "down" 1MB) (Get-Theirs "($escaped)\Bytes Received/sec" { $_ / 1MB }) 0.05 0.1 "0.00" -Rate
  Compare-Reading "$($card.name) up, MB/s" (Get-Ours $this "up" 1MB) (Get-Theirs "($escaped)\Bytes Sent/sec" { $_ / 1MB }) 0.05 0.1 "0.00" -Rate
}

$table | Format-Table -AutoSize | Out-String -Width 160 | Write-Host
if ($failed) { Write-Host "$failed too far apart."; exit 1 }
Write-Host "All of them agree."
