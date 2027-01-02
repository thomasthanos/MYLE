<#
.SYNOPSIS
  Measures what the Touch Dashboard costs, beside what it may cost.

.DESCRIPTION
  Three times 20 seconds with the dashboard open, then once it is closed the
  same again: processor time and private memory of MYLE and its web pages. The
  difference is the dashboard. It also shows how long one look at each part of
  the PC takes, and that nothing goes on reading after the dashboard.

  The limits are those of docs/plans/touch-dashboard.md, section 6.

  With -Hours it only looks on instead, once a minute, for as long as that: what
  grows, and by how much. Nobody has to press anything.

.PARAMETER Id
  The process of MYLE. Without it, the one that runs.

.PARAMETER Once
  Only measures MYLE as it is now, and gives the numbers back.

.PARAMETER Hours
  Looks on for so long, with the dashboard open. 8 before a release.

.PARAMETER Log
  Where each minute is written, as CSV. Without it, in backend/target.

.EXAMPLE
  ./scripts/measure-dashboard.ps1

.EXAMPLE
  ./scripts/measure-dashboard.ps1 -Hours 8
#>
[CmdletBinding()]
param([int]$Id, [ValidateRange(5, 600)][int]$Seconds = 20, [switch]$Once, [ValidateRange(0, 72)][double]$Hours, [string]$Log)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
if (-not $Id) {
  $found = @(Get-Process MYLE -ErrorAction SilentlyContinue)
  if ($found.Count -ne 1) { throw "$($found.Count) copies of MYLE are running. Say which one with -Id." }
  $Id = $found[0].Id
}

Add-Type -Namespace Myle -Name Native -MemberDefinition @'
[DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint id);
[DllImport("kernel32.dll")] static extern bool QueryProcessCycleTime(IntPtr process, out ulong cycles);
public static ulong CyclesOf(int id) {
  IntPtr process = OpenProcess(0x1000, false, (uint)id);
  ulong cycles = 0;
  if (process != IntPtr.Zero) { QueryProcessCycleTime(process, out cycles); CloseHandle(process); }
  return cycles;
}
[DllImport("user32.dll")] static extern uint GetGuiResources(IntPtr process, uint kind);
public static uint DrawingOf(int id) {
  IntPtr process = OpenProcess(0x0400, false, (uint)id);
  if (process == IntPtr.Zero) return 0;
  uint drawing = GetGuiResources(process, 0) + GetGuiResources(process, 1);
  CloseHandle(process);
  return drawing;
}
[DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
[DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
[DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr thread, out IntPtr name);
[DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr memory);
public static string NameOf(int id) {
  IntPtr thread = OpenThread(0x0800, false, (uint)id), name;
  if (thread == IntPtr.Zero) return "";
  try {
    if (GetThreadDescription(thread, out name) < 0) return "";
    try { return System.Runtime.InteropServices.Marshal.PtrToStringUni(name); } finally { LocalFree(name); }
  } finally { CloseHandle(thread); }
}
'@

function Get-Family([int]$Parent) {
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId
  $ids = @($Parent)
  do {
    $before = $ids.Count
    $ids += @($all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | ForEach-Object { [int]$_.ProcessId })
  } while ($ids.Count -gt $before)
  $ids
}
# Counted in the processor's own cycles. Windows' processor time is taken 64 times a second, too seldom for something that
# works for a millisecond at a time.
$hertz = (Get-CimInstance Win32_Processor | Select-Object -First 1).MaxClockSpeed * 1e6
function Measure-Myle {
  $ids = Get-Family $Id
  $used = { ($ids | ForEach-Object { [Myle.Native]::CyclesOf($_) } | Measure-Object -Sum).Sum }
  $rounds = foreach ($round in 1..3) {
    $clock = [Diagnostics.Stopwatch]::StartNew(); $before = & $used
    Start-Sleep $Seconds
    100 * ((& $used) - $before) / $hertz / $clock.Elapsed.TotalSeconds
  }
  $processes = @(Get-Process -Id $ids -ErrorAction SilentlyContinue)
  [pscustomobject]@{
    Processes = $processes.Count
    MemoryMB  = ($processes | Measure-Object PrivateMemorySize64 -Sum).Sum / 1MB
    # The middle one of three: something else may happen in one of them.
    Processor = @($rounds | Sort-Object)[1]
    Rounds    = ($rounds | ForEach-Object { $_.ToString("n2") }) -join ", "
    Readers   = @((Get-Process -Id $Id).Threads | ForEach-Object { [Myle.Native]::NameOf($_.Id) } | Where-Object { $_ -match "^(sensor-|touch-readings)" }).Count
  }
}
if ($Once) { return Measure-Myle }

# One minute: the private memory of each part in MB, and what else could pile up.
function Get-Minute([DateTime]$Begun) {
  $ids = Get-Family $Id
  $lines = @{}
  Get-CimInstance Win32_Process -Property ProcessId, CommandLine | Where-Object { $_.ProcessId -in $ids } | ForEach-Object { $lines[[int]$_.ProcessId] = [string]$_.CommandLine }
  $row = [ordered]@{ Hour = [math]::Round(((Get-Date) - $Begun).TotalHours, 3); Myle = 0.0; Browser = 0.0; Graphics = 0.0; Pages = 0.0; Other = 0.0; Sensors = 0.0; Total = 0.0; Handles = 0; Threads = 0; Drawing = [Myle.Native]::DrawingOf($Id) }
  foreach ($process in Get-Process -Id $ids -ErrorAction SilentlyContinue) {
    $part = if ($process.Id -eq $Id) { "Myle" } elseif ($lines[$process.Id] -match "--type=([\w-]+)") { switch ($Matches[1]) { "renderer" { "Pages" } "gpu-process" { "Graphics" } default { "Other" } } } else { "Browser" }
    $row[$part] += $process.PrivateMemorySize64 / 1MB
    $row.Handles += $process.HandleCount
    $row.Threads += $process.Threads.Count
  }
  # Windows' own service for the temperatures, if it runs.
  foreach ($service in Get-Process myle-sensors -ErrorAction SilentlyContinue) { $row.Sensors += $service.PrivateMemorySize64 / 1MB }
  $row.Total = $row.Myle + $row.Browser + $row.Graphics + $row.Pages + $row.Other + $row.Sensors
  $row.Seconds = ((Get-Date) - $Begun).TotalSeconds
  $row.Cycles = ($ids | ForEach-Object { [Myle.Native]::CyclesOf($_) } | Measure-Object -Sum).Sum
  [pscustomobject]$row
}
function Get-Middle($Rows, [string]$Column) {
  $sorted = @($Rows | ForEach-Object { [double]$_.$Column } | Sort-Object)
  if ($sorted.Count) { $sorted[[math]::Floor($sorted.Count / 2)] } else { 0 }
}
if ($Hours) {
  if (-not $Log) { $Log = Join-Path $root "backend/target/dashboard-$(Get-Date -Format yyyyMMdd-HHmm).csv" }
  $begun = Get-Date; $rows = [System.Collections.Generic.List[object]]::new(); $before = $null
  # The older PowerShell would write a line of its own above it.
  $plain = if ($PSVersionTable.PSVersion.Major -lt 6) { @{ NoTypeInformation = $true } } else { @{} }
  while (((Get-Date) - $begun).TotalHours -lt $Hours) {
    if (-not (Get-Process -Id $Id -ErrorAction SilentlyContinue)) { Write-Host "MYLE has ended."; break }
    $row = Get-Minute $begun
    # Of one core, since the minute before. A page that is opened anew begins at nothing.
    $percent = if ($before -and $row.Cycles -gt $before.Cycles) { 100 * ($row.Cycles - $before.Cycles) / $hertz / ($row.Seconds - $before.Seconds) } else { 0 }
    $row | Add-Member Processor ([math]::Round($percent, 2))
    $before = $row; $rows.Add($row)
    $row | Select-Object * -ExcludeProperty Cycles, Seconds | ForEach-Object { foreach ($one in $_.PSObject.Properties) { if ($one.Value -is [double]) { $one.Value = [math]::Round($one.Value, 2).ToString([cultureinfo]::InvariantCulture) } }; $_ } | Export-Csv $Log -Append @plain
    Start-Sleep ([math]::Max(1, 60 - ((Get-Date) - $begun).TotalSeconds % 60))
  }
  # The first ten minutes everything is still being loaded. After that, the first half hour against the last one.
  $last = $rows[$rows.Count - 1].Hour; $first = @($rows | Where-Object { $_.Hour -ge 0.17 -and $_.Hour -lt 0.67 }); $end = @($rows | Where-Object { $_.Hour -ge $last - 0.5 })
  if ($last -lt 1.2 -or -not $first) { Write-Host "Too short to tell: $([math]::Round($last, 2)) hours. Each minute is in $Log"; return }
  "Myle", "Browser", "Graphics", "Pages", "Other", "Sensors", "Total", "Handles", "Threads", "Drawing", "Processor" | ForEach-Object {
    $then = Get-Middle $first $_; $now = Get-Middle $end $_
    [pscustomobject]@{ What = $_; "At first" = $then.ToString("n1"); "At the end" = $now.ToString("n1"); Grown = ($now - $then).ToString("n1"); Limit = if ($_ -eq "Total") { "10 MB" } else { "" }; Result = if ($_ -ne "Total") { "" } elseif ($now - $then -le 10) { "ok" } else { "TOO MUCH" } }
  } | Format-Table -AutoSize | Out-String -Width 160 | Write-Host
  Write-Host "$([math]::Round($last, 2)) hours, $($rows.Count) looks. Each minute is in $Log"
  return
}

Read-Host "Open the dashboard on its first view, leave it alone, and press Enter"
$open = Measure-Myle
Read-Host "Close the dashboard, wait ten seconds, and press Enter"
$closed = Measure-Myle

& cargo build --quiet --manifest-path (Join-Path $root "backend/Cargo.toml") --locked --package myle-sensors --example readings
if ($LASTEXITCODE) { throw "The readings did not build." }
$looks = & cmd /c "`"$(Join-Path $root "backend/target/debug/examples/readings.exe")`" $Seconds 2>&1 >nul"

$memory = $open.MemoryMB - $closed.MemoryMB
$processor = $open.Processor - $closed.Processor
$rows = @(
  [pscustomobject]@{ What = "Private memory, MB"; Open = $open.MemoryMB.ToString("n0"); Closed = $closed.MemoryMB.ToString("n0"); Dashboard = $memory.ToString("n0"); Limit = "160"; Result = if ($memory -le 160) { "ok" } else { "TOO MUCH" } }
  [pscustomobject]@{ What = "Processor, % of one core"; Open = $open.Processor.ToString("n2"); Closed = $closed.Processor.ToString("n2"); Dashboard = $processor.ToString("n2"); Limit = "2"; Result = if ($processor -le 2) { "ok" } else { "TOO MUCH" } }
  [pscustomobject]@{ What = "Threads that read"; Open = $open.Readers; Closed = $closed.Readers; Dashboard = ""; Limit = "0 when closed"; Result = if ($open.Readers -gt 0 -and $closed.Readers -eq 0) { "ok" } else { "WRONG" } }
)
$rows | Format-Table -AutoSize | Out-String -Width 160 | Write-Host
"In each round, open: $($open.Rounds). Closed: $($closed.Rounds)." | Write-Host
$looks | Write-Host
