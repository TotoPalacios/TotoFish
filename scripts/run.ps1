param(
    [string]$HostAddr = "127.0.0.1",
    [int]$Port = 8000,
    [switch]$NoBrowser
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$Exe = Join-Path $Root ".venv\Scripts\totofish.exe"

if (-not (Test-Path $Exe)) {
    throw "TotoFish is not installed yet. Run .\scripts\setup.ps1 first."
}

$ArgsList = @("serve", "--host", $HostAddr, "--port", "$Port")
if ($NoBrowser) {
    $ArgsList += "--no-browser"
}

& $Exe @ArgsList
