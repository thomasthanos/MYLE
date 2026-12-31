<#
.SYNOPSIS
  Measures what the Touch Dashboard costs, beside what it may cost.

.DESCRIPTION
  Three times 20 seconds with the dashboard open, then once it is closed the
  same again: processor time and private memory of MYLE and its web pages. The
  difference is the dashboard. It also shows how long one look at each part of
  the PC takes, and that nothing goes on reading after the dashboard.

  The limits are those of docs/plans/touch-dashboard.md, section 6.

.PARAMETER Id
  The process of MYLE. Without it, the one that runs.

.PARAMETER Once
  Only measures MYLE as it is now, and gives the numbers back.

.EXAMPLE
  ./scripts/measure-dashboard.ps1
#>
[CmdletBinding()]
param([int]$Id, [ValidateRange(5, 600)][int]$Seconds = 20, [switch]$Once)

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
