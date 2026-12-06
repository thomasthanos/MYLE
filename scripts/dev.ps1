<#
.SYNOPSIS
  Runs MYLE in development.

.EXAMPLE
  ./scripts/dev.ps1            # npm run dev
  ./scripts/dev.ps1 -- --bin   # arguments go to tauri dev
#>
param([Parameter(ValueFromRemainingArguments = $true)][string[]]$Rest)

$root = Split-Path -Parent $PSScriptRoot

try {
  Push-Location $root
  if ($Rest.Count) {
    & npm run dev -- @Rest
  } else {
    & npm run dev
  }
} finally {
  Pop-Location
}
