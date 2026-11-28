$ErrorActionPreference = 'Stop'

# Bind in memory. Compile-time helpers would write script/compiler inputs to the temporary directory.
$name = [Reflection.AssemblyName]::new('MyleMaintenance')
$assembly = [AppDomain]::CurrentDomain.DefineDynamicAssembly($name, 'Run')
$type = $assembly.DefineDynamicModule('Native').DefineType('MyleMaintenanceNative', 'Public, Abstract, Sealed')
$method = $type.DefinePInvokeMethod('CreateFileW', 'kernel32.dll', 'Public, Static, PinvokeImpl',
    'Standard', [Microsoft.Win32.SafeHandles.SafeFileHandle],
    [Type[]]@([string], [uint32], [uint32], [IntPtr], [uint32], [uint32], [IntPtr]), 'Winapi', 'Unicode')
$method.SetImplementationFlags($method.GetMethodImplementationFlags() -bor [Reflection.MethodImplAttributes]::PreserveSig)
$native = $type.CreateType()

function New-MyleFile([string] $path, [IO.FileAccess] $access) {
    $write = [uint32]1073741824
    $readWrite = [uint32]3221225472
    $desired = if ($access -eq [IO.FileAccess]::ReadWrite) { $readWrite } else { $write }
    # Allow MYLE to read while this process holds the file. Use exclusive creation on the final component.
    $shareRead = 1
    $createNew = 1
    $openReparsePoint = 0x00200000
    $handle = $native::CreateFileW($path, $desired, $shareRead, [IntPtr]::Zero, $createNew, $openReparsePoint, [IntPtr]::Zero)
    if ($handle.IsInvalid) {
        $handle.Dispose()
        throw 'Cannot create a maintenance workspace file.'
    }
    # The 1-byte buffer makes each nonempty write visible to the reader immediately.
    return [IO.FileStream]::new($handle, $access, 1)
}

function Invoke-MyleStep([string] $arguments, [string] $stop) {
    if ($stop -and (Test-Path -LiteralPath $stop)) { return 1223 }

    $start = [Diagnostics.ProcessStartInfo]::new($commandShell, $arguments)
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.CreateNoWindow = $true
    $process = [Diagnostics.Process]::Start($start)
    try {
        # Keep the process handle so the exit code remains available after polling.
        $null = $process.Handle
        # cmd merges the tool's streams into a single pipe. Copy its bytes without decoding them.
        $pipe = $process.StandardOutput.BaseStream
        $buffer = [byte[]]::new(8192)
        $read = $pipe.ReadAsync($buffer, 0, $buffer.Length)
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $nextStopCheck = 0
        $exitedAt = -1
        while ($true) {
            if ($read) {
                if ($read.Wait(200)) {
                    $count = $read.Result
                    if ($count -eq 0) {
                        $read = $null
                    } else {
                        $logStream.Write($buffer, 0, $count)
                        $read = $pipe.ReadAsync($buffer, 0, $buffer.Length)
                    }
                }
            } elseif (-not $process.HasExited) {
                $null = $process.WaitForExit(200)
            }

            $elapsed = $clock.ElapsedMilliseconds
            if ($process.HasExited) {
                if (-not $read) { break }
                # A descendant may keep the pipe open after its parent exits.
                if ($exitedAt -lt 0) { $exitedAt = $elapsed }
                if ($elapsed - $exitedAt -ge 1000) { break }
            } elseif ($stop -and $elapsed -ge $nextStopCheck) {
                $nextStopCheck = $elapsed + 200
                if (Test-Path -LiteralPath $stop) {
                    & $taskkill /PID $process.Id /T /F | Out-Null
                    $stop = ''
                }
            }
        }
        return $process.ExitCode
    } finally {
        $process.Dispose()
    }
}
