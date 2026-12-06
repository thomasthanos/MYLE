# Restarts the Bluetooth Support Service after its pending transitions settle.
#
# Sourced into every maintenance script by the runner, which then calls
# Invoke-MyleBluetoothRestart. The runner's preamble already provides:
#   $logStream    the log file the app tails (bytes, shared with the app)
#   $ErrorActionPreference = 'Stop'
#
# A service that is starting or stopping cannot be restarted, so it is waited
# for first; a run that cannot restart it says why and exits non-zero.

function Write-MyleLine([string] $text) {
    $bytes = [Text.Encoding]::UTF8.GetBytes($text + "`r`n")
    $logStream.Write($bytes, 0, $bytes.Length)
    $logStream.Flush()
}

# Waits until the service reports one of the wanted states, or the time is up.
function Wait-MyleServiceState([string] $name, [string[]] $wanted, [int] $seconds) {
    $until = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $until) {
        $service = Get-Service -Name $name -ErrorAction SilentlyContinue
        if ($null -eq $service) { return $false }
        if ($wanted -contains [string] $service.Status) { return $true }
        Start-Sleep -Milliseconds 250
    }
    return $false
}

function Invoke-MyleBluetoothRestart {
    $name = 'bthserv'
    $service = Get-Service -Name $name -ErrorAction SilentlyContinue
    if ($null -eq $service) {
        Write-MyleLine 'Bluetooth: this PC has no Bluetooth Support Service, so there was nothing to restart.'
        exit 1
    }

    # A pending transition (starting or stopping) has to finish first.
    if (-not (Wait-MyleServiceState $name @('Running', 'Stopped') 20)) {
        Write-MyleLine 'Bluetooth: the service stayed in a pending state; trying to stop it anyway.'
    }

    try {
        $service = Get-Service -Name $name -ErrorAction SilentlyContinue
        if ($null -ne $service -and [string] $service.Status -ne 'Stopped') {
            Write-MyleLine 'Bluetooth: stopping the service...'
            Stop-Service -Name $name -Force -ErrorAction Stop
            if (-not (Wait-MyleServiceState $name @('Stopped') 30)) {
                Write-MyleLine 'Bluetooth: the service did not stop.'
                exit 1
            }
        }
        Write-MyleLine 'Bluetooth: starting the service...'
        Start-Service -Name $name -ErrorAction Stop
        if (-not (Wait-MyleServiceState $name @('Running') 30)) {
            Write-MyleLine 'Bluetooth: the service did not start.'
            exit 1
        }
        Write-MyleLine 'Bluetooth: restarted.'
        exit 0
    } catch {
        Write-MyleLine ('Bluetooth: ' + $_.Exception.Message)
        exit 1
    }
}
