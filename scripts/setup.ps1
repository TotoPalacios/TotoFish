param(
    [string]$Python = ""
)

$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

function Test-PythonExe {
    param([string]$ExePath)
    if ([string]::IsNullOrWhiteSpace($ExePath) -or -not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
        return $false
    }
    # drop to Continue so stderr from native apps or Store stubs does not abort in PowerShell 5.1
    $prevPref = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $output = @(& $ExePath -c "import sys; print('TOTOFISH_PY_OK' if sys.version_info >= (3, 11) else 'OLD')" 2>$null)
        $code = $LASTEXITCODE
    } catch {
        return $false
    } finally {
        $ErrorActionPreference = $prevPref
    }
    if ($code -ne 0 -or $output.Count -eq 0) {
        return $false
    }
    return ($output[0].ToString().Trim() -eq "TOTOFISH_PY_OK")
}

function Find-Python {
    param([string]$ExplicitPath)

    if (-not [string]::IsNullOrWhiteSpace($ExplicitPath)) {
        if (Test-PythonExe -ExePath $ExplicitPath) {
            return (Resolve-Path -LiteralPath $ExplicitPath).Path
        }
        throw "Python executable '$ExplicitPath' was not found or is older than Python 3.11."
    }

    $pyCmd = Get-Command "py" -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($pyCmd) {
        $prevPref = $ErrorActionPreference
        $ErrorActionPreference = "Continue"
        try {
            foreach ($tag in @("-3.13", "-3.12", "-3.11", "-3")) {
                $lines = @(& $pyCmd.Source $tag -c "import sys; print(sys.executable if sys.version_info >= (3, 11) else '')" 2>$null)
                if ($LASTEXITCODE -eq 0 -and $lines.Count -gt 0) {
                    $candidate = $lines[0].ToString().Trim()
                    if (Test-PythonExe -ExePath $candidate) {
                        return $candidate
                    }
                }
            }
        } catch {
            # fall through to PATH and standard install directories
        } finally {
            $ErrorActionPreference = $prevPref
        }
    }

    $storeCandidates = @()
    $pathCmds = @(Get-Command "python", "python3" -All -CommandType Application -ErrorAction SilentlyContinue)
    foreach ($cmd in $pathCmds) {
        $src = $cmd.Source
        if ([string]::IsNullOrWhiteSpace($src)) {
            continue
        }
        if ($src -like "*\WindowsApps\*") {
            $storeCandidates += $src
            continue
        }
        if (Test-PythonExe -ExePath $src) {
            return $src
        }
    }

    $patterns = @()
    if ($env:LocalAppData) {
        $patterns += (Join-Path $env:LocalAppData "Programs\Python\Python3*\python.exe")
    }
    if ($env:ProgramFiles) {
        $patterns += (Join-Path $env:ProgramFiles "Python3*\python.exe")
    }
    if ($env:AppData) {
        $patterns += (Join-Path $env:AppData "uv\python\cpython-3.*\python.exe")
    }
    foreach ($pattern in $patterns) {
        $hits = @(Get-ChildItem -Path $pattern -File -ErrorAction SilentlyContinue | Sort-Object -Property FullName -Descending)
        foreach ($hit in $hits) {
            if (Test-PythonExe -ExePath $hit.FullName) {
                return $hit.FullName
            }
        }
    }

    $fixedPaths = @()
    if ($env:USERPROFILE) {
        $fixedPaths += (Join-Path $env:USERPROFILE "miniconda3\python.exe")
        $fixedPaths += (Join-Path $env:USERPROFILE "anaconda3\python.exe")
    }
    if ($env:LocalAppData) {
        $fixedPaths += (Join-Path $env:LocalAppData "miniconda3\python.exe")
    }
    if ($env:ProgramData) {
        $fixedPaths += (Join-Path $env:ProgramData "miniconda3\python.exe")
        $fixedPaths += (Join-Path $env:ProgramData "anaconda3\python.exe")
    }
    foreach ($fp in $fixedPaths) {
        if (Test-PythonExe -ExePath $fp) {
            return $fp
        }
    }

    # try WindowsApps entries last so the Store alias stub is bypassed when a real install exists
    foreach ($src in $storeCandidates) {
        if (Test-PythonExe -ExePath $src) {
            return $src
        }
    }

    return $null
}

function Test-NodeReady {
    $npmCmd = Get-Command "npm" -ErrorAction SilentlyContinue | Select-Object -First 1
    $nodeCmd = Get-Command "node" -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $npmCmd -or -not $nodeCmd) {
        return $false
    }
    $prevPref = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        & $nodeCmd.Source -e "process.exit(parseInt(process.versions.node.split('.')[0], 10) >= 20 ? 0 : 1)" 2>$null
        $code = $LASTEXITCODE
    } catch {
        return $false
    } finally {
        $ErrorActionPreference = $prevPref
    }
    return ($code -eq 0)
}

function Invoke-Checked {
    param(
        [string]$Label,
        [scriptblock]$Action
    )
    $prevPref = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $global:LASTEXITCODE = 0
    try {
        & $Action
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevPref
    }
    if ($code -ne 0) {
        throw "$Label failed (exit code $code)."
    }
}

Write-Host "Setting up TotoFish in $Root..."

$PythonExe = Find-Python -ExplicitPath $Python
if (-not $PythonExe) {
    Write-Host "Python 3.11+ was not found (the Windows 'python' command may be pointing to the Microsoft Store alias)." -ForegroundColor Red
    Write-Host "Install Python 3.12 with: winget install Python.Python.3.12"
    Write-Host "Or download from https://www.python.org/downloads/ and check 'Add python.exe to PATH'."
    Write-Host "Then reopen PowerShell and re-run .\scripts\setup.ps1 (or pass -Python 'C:\path\to\python.exe')."
    exit 1
}

if (-not (Test-NodeReady)) {
    Write-Host "Node.js 20+ and npm are required to build the frontend bundle." -ForegroundColor Red
    Write-Host "Install Node.js LTS with: winget install OpenJS.NodeJS.LTS"
    Write-Host "Or download from https://nodejs.org/, then reopen PowerShell and re-run .\scripts\setup.ps1."
    exit 1
}

Write-Host "Using Python: $PythonExe"

if (-not (Test-Path -LiteralPath ".venv\Scripts\python.exe" -PathType Leaf)) {
    if (Test-Path -LiteralPath ".venv") {
        Invoke-Checked -Label "Recreating incomplete virtual environment" -Action { & $PythonExe -m venv --clear ".venv" }
    } else {
        Invoke-Checked -Label "Creating virtual environment" -Action { & $PythonExe -m venv ".venv" }
    }
}

Invoke-Checked -Label "Upgrading pip" -Action { & ".\.venv\Scripts\python.exe" -m pip install --upgrade pip }
Invoke-Checked -Label "Installing TotoFish package" -Action { & ".\.venv\Scripts\python.exe" -m pip install -e . }

Push-Location "frontend"
try {
    Invoke-Checked -Label "Installing frontend dependencies (npm ci)" -Action { npm ci }
    Invoke-Checked -Label "Building frontend bundle (npm run build)" -Action { npm run build }
} finally {
    Pop-Location
}

Invoke-Checked -Label "Installing native Stockfish" -Action { & ".\.venv\Scripts\totofish.exe" install-engine }
Invoke-Checked -Label "Running totofish doctor" -Action { & ".\.venv\Scripts\totofish.exe" doctor }

Write-Host "Setup complete. Launch TotoFish anytime with .\scripts\run.ps1"
