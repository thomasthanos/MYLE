<#
.SYNOPSIS
  Holds the temperatures of processor and memory, as MYLE Sensors reads them,
  against LibreHardwareMonitor. (That one reads fans only after it has written
  to the board's chip: those are held against MSI Center, by eye.)

.DESCRIPTION
  For a minute, once a second, both are asked at the same moment: first with
  the PC as it is, and then with every core busy. More than 2 degrees apart
  (docs/plans/touch-dashboard.md) ends it with 1.

  It takes an administrator, because LibreHardwareMonitor does, and MYLE Sensors
  in its place: "Turn on all temperatures" on the Touch Dashboard. The
  dashboard has to be closed: MYLE Sensors speaks to one at a time.

.PARAMETER Library
  LibreHardwareMonitorLib.dll, with everything that it needs beside it.

.PARAMETER Report
  A file that gets the result as well.

.EXAMPLE
  ./scripts/compare-temperatures.ps1 -Library C:\LibreHardwareMonitor\LibreHardwareMonitorLib.dll
#>
#Requires -Version 7
[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$Library,
  [string]$Report,
  [ValidateRange(5, 300)][int]$Rest = 25,
  [ValidateRange(10, 300)][int]$Work = 35
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
$ALLOWED = 2
# So long the processor takes to get warm: until then it changes faster than two programs can look at it.
$WARMING = 8

Add-Type -TypeDefinition @"
using System; using System.Threading;
public static class Busy {
  static volatile bool on;
  public static void Begin() {
    on = true;
    for (int core = 0; core < Environment.ProcessorCount; core++) {
      new Thread(() => { double x = 1; while (on) for (int i = 0; i < 100000; i++) x = Math.Sqrt(x * 1.000001 + 1); }) { IsBackground = true, Priority = ThreadPriority.Lowest }.Start();
    }
  }
  public static void End() { on = false; }
}
"@
Add-Type -Path (Resolve-Path -LiteralPath $Library)
$computer = [LibreHardwareMonitor.Hardware.Computer]::new()
$computer.IsCpuEnabled = $true
$computer.IsMemoryEnabled = $true
$computer.Open()
$pipe = $null
try {
  $cpu = $computer.Hardware | Where-Object { "$($_.HardwareType)" -eq "Cpu" } | Select-Object -First 1
  # The modules, in the order of their slots, as MYLE Sensors has them too. Of the temperatures of each the first is its own, and the others are limits.
  $modules = @($computer.Hardware | Where-Object { "$($_.HardwareType)" -eq "Memory" -and ($_.Sensors | Where-Object { "$($_.SensorType)" -eq "Temperature" }) })
  function Get-Theirs([string]$Name) { ($cpu.Sensors | Where-Object { "$($_.SensorType)" -eq "Temperature" -and $_.Name -eq $Name } | Select-Object -First 1).Value }
  $cpu.Update()
  if ($null -eq (Get-Theirs "CPU Package")) { throw "LibreHardwareMonitor reads nothing: run this as an administrator." }

  Start-Service MyleSensors
  $pipe = [IO.Pipes.NamedPipeClientStream]::new(".", "MYLE Sensors", [IO.Pipes.PipeDirection]::In)
  try { $pipe.Connect(5000) } catch { throw "MYLE Sensors does not answer. Close the dashboard: it speaks to one at a time." }
  $lines = [IO.StreamReader]::new($pipe)
  Write-Host "$($lines.ReadLine()) and LibreHardwareMonitor $($computer.GetType().Assembly.GetName().Version), on $($cpu.Name)"

  # All that it says at once, up to an empty line: each line by its first word.
  function Read-Round {
    $round = @{ cpu = ""; memory = "" }
    while ($line = $lines.ReadLine()) { $what, $rest = $line -split " ", 2; $round[$what] = $rest }
    $round
  }
  $pairs = foreach ($phase in "at rest", "busy") {
    if ($phase -eq "busy") { [Busy]::Begin() }
    $seconds = if ($phase -eq "busy") { $Work } else { $Rest }
    foreach ($second in 1..$seconds) {
      # It speaks every second, right after it has looked.
      $said = Read-Round
      $cpu.Update()
      if ($said.cpu -notmatch "^\d+ \d+( (\d+|-))+$") { throw "MYLE Sensors says: $($said.cpu)" }
      $limit, $package, $cores = $said.cpu -split " "
      $hottest = ($cores | Where-Object { $_ -ne "-" } | Measure-Object -Maximum).Maximum
      Write-Progress "The processor $phase" "MYLE $package, LibreHardwareMonitor $([Math]::Round((Get-Theirs 'CPU Package')))" -PercentComplete (100 * $second / $seconds)
      if ($phase -eq "busy" -and $second -le $WARMING) { continue }
      [pscustomobject]@{ Phase = $phase; What = "the whole chip"; Mine = [double]$package; Theirs = [double](Get-Theirs "CPU Package") }
      [pscustomobject]@{ Phase = $phase; What = "the hottest core"; Mine = [double]$hottest; Theirs = [double](Get-Theirs "Core Max") }
      if ($said.memory -match "^\S+( \d+ \S+)+$" -and $second % 5 -eq 0) {
        $slots = @($said.memory -split " " | Select-Object -Skip 1)
        for ($at = 0; $at -lt $slots.Count -and $modules.Count -eq $slots.Count / 2; $at += 2) {
          if ($slots[$at + 1] -eq "-") { continue }
          $module = $modules[$at / 2]
          $module.Update()
          $sensor = $module.Sensors | Where-Object { "$($_.SensorType)" -eq "Temperature" } | Select-Object -First 1
          [pscustomobject]@{ Phase = $phase; What = "the memory in slot $($slots[$at])"; Mine = [double]::Parse($slots[$at + 1], [cultureinfo]::InvariantCulture); Theirs = [double]$sensor.Value }
        }
      }
    }
  }
} finally {
  [Busy]::End()
  if ($pipe) { $pipe.Dispose() }
  $computer.Close()
}

$failed = 0
$table = foreach ($group in $pairs | Group-Object Phase, What) {
  $mine = ($group.Group.Mine | Measure-Object -Average).Average
  $theirs = ($group.Group.Theirs | Measure-Object -Average).Average
  $apart = @($group.Group | ForEach-Object { [Math]::Abs($_.Mine - $_.Theirs) } | Sort-Object)
  $good = [Math]::Abs($mine - $theirs) -le $ALLOWED -and $apart[[int][Math]::Floor(($apart.Count - 1) / 2)] -le $ALLOWED
  if (-not $good) { $failed++ }
  [pscustomobject]@{
    Processor = $group.Group[0].Phase; Temperature = $group.Group[0].What; MYLE = $mine.ToString("0.0"); Reference = $theirs.ToString("0.0")
    Apart = ($mine - $theirs).ToString("0.0"); "A usual pair" = $apart[[int][Math]::Floor(($apart.Count - 1) / 2)].ToString("0.0"); Farthest = $apart[-1].ToString("0.0"); Pairs = $apart.Count
    Result = if ($good) { "ok" } else { "TOO FAR" }
  }
}
$text = ($table | Format-Table -AutoSize | Out-String -Width 160).Trim() + "`n" + $(if ($failed) { "$failed too far apart." } else { "All of them agree." })
Write-Host $text
if ($Report) { Set-Content -LiteralPath $Report -Value $text -Encoding utf8 }
exit $(if ($failed) { 1 } else { 0 })
