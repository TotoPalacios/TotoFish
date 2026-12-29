$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

Write-Host "Setting up TotoFish in $Root..."
if (-not (Test-Path ".venv")) {
    python -m venv .venv
}

& ".\.venv\Scripts\python.exe" -m pip install --upgrade pip
& ".\.venv\Scripts\python.exe" -m pip install -e .

Push-Location "frontend"
try {
    npm ci
    npm run build
} finally {
    Pop-Location
}

& ".\.venv\Scripts\totofish.exe" install-engine
& ".\.venv\Scripts\totofish.exe" doctor

Write-Host "Setup complete. Launch TotoFish anytime with .\scripts\run.ps1"
