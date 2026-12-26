# Upberth windows development

- **Source:** https://github.com/Nxdus/upberth/blob/09185162edc9a6e4c2ed7d7db0b51016f7f9dbbc/scripts/dev.ps1
- **Collected:** 2026-12-26
- **Published:** Unknown
- **Repository path:** scripts/dev.ps1

```powershell
param(
    [int]$PgPort = $(if ($env:UPBERTH_DEV_PG_PORT) { [int]$env:UPBERTH_DEV_PG_PORT } else { 5434 }),
    [switch]$DbOnly,
    [switch]$NoAgent,
    [switch]$NoWeb
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot

$started = @()

function Test-LocalPort([int]$Port) {
    $client = New-Object System.Net.Sockets.TcpClient
    try {
        $iar = $client.BeginConnect("127.0.0.1", $Port, $null, $null)
        $connected = $iar.AsyncWaitHandle.WaitOne(250, $false)
        if ($connected -and $client.Connected) {
            $client.EndConnect($iar)
            return $true
        }
        return $false
    } catch {
        return $false
    } finally {
        $client.Close()
    }
}

try {
    $env:UPBERTH_DEV_PG_PORT = "$PgPort"
    Write-Host "Starting PostgreSQL dev container on 127.0.0.1:$PgPort..." -ForegroundColor Cyan
    docker compose -f (Join-Path $repoRoot "docker-compose.dev.yml") up -d --wait
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to start PostgreSQL dev container."
    }

    $env:DATABASE_URL = "postgres://upberth:upberth_dev_password@127.0.0.1:$PgPort/upberth"
    Write-Host "DATABASE_URL=$env:DATABASE_URL" -ForegroundColor Green

    if ($DbOnly) {
        return
    }

    if (Test-LocalPort 8080) {
        throw "Port 8080 is already in use. Stop the existing upberth-server first, then re-run this script."
    }

    $serverProc = Start-Process -FilePath "cargo" -ArgumentList "run", "-p", "upberth-server" -WorkingDirectory $repoRoot -NoNewWindow -PassThru
    $started += $serverProc

    Write-Host "Waiting for upberth-server on http://127.0.0.1:8080/health..." -ForegroundColor Cyan
    $ready = $false
    for ($i = 0; $i -lt 120; $i++) {
        if ($serverProc.HasExited) {
            throw "upberth-server exited early with code $($serverProc.ExitCode)."
        }
        try {
            $health = Invoke-RestMethod -Uri "http://127.0.0.1:8080/health" -TimeoutSec 2
            if ($health.database -eq "connected") {
                Write-Host "upberth-server ready (database: $($health.database))" -ForegroundColor Green
                $ready = $true
                break
            }
        } catch {
            # Still starting up
        }
        Start-Sleep -Seconds 1
    }
    if (-not $ready) {
        throw "Timed out waiting for upberth-server with connected PostgreSQL."
    }

    if (-not $NoAgent) {
        if (-not $env:UPBERTH_SERVER_URL) { $env:UPBERTH_SERVER_URL = "ws://127.0.0.1:8080/agent/ws" }
        if (-not $env:UPBERTH_NODE_NAME) { $env:UPBERTH_NODE_NAME = "local-dev" }
        $agentProc = Start-Process -FilePath "cargo" -ArgumentList "run", "-p", "upberth-agent" -WorkingDirectory $repoRoot -NoNewWindow -PassThru
        $started += $agentProc
    }

    if (-not $NoWeb) {
        if (Test-LocalPort 3000) {
            Write-Host "Port 3000 already listening; skipping web dev server." -ForegroundColor Yellow
        } else {
            $webProc = Start-Process -FilePath "bun" -ArgumentList "run", "dev" -WorkingDirectory (Join-Path $repoRoot "apps\web") -NoNewWindow -PassThru
            $started += $webProc
        }
    }

    Write-Host "Dev stack running. Press Ctrl+C to stop app processes (PostgreSQL stays running)." -ForegroundColor Green
    $serverProc.WaitForExit()
} finally {
    foreach ($proc in $started) {
        if ($proc -and -not $proc.HasExited) {
            cmd /c "taskkill /T /F /PID $($proc.Id)" > $null 2>&1
        }
    }
    Pop-Location
}
```
