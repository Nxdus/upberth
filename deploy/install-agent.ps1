#Requires -Version 5.1
<#
.SYNOPSIS
    Upberth Node Agent headless installer for Windows (Scheduled Task as SYSTEM).
.EXAMPLE
    & ([scriptblock]::Create((irm https://head.example.com/install-node.ps1))) -Token ub_enroll_... -Name win-node-01
#>
param(
    [string]$ControlPlaneUrl = "",
    [Parameter(Mandatory = $true)]
    [string]$Token,
    [string]$Name = $env:COMPUTERNAME,
    [string]$Version = "latest",
    [string]$Repo = "Nxdus/upberth",
    [string]$BinPath = "",
    [string]$CaddyAdminUrl = "http://127.0.0.1:2019"
)

$ErrorActionPreference = "Stop"

$defaultControlPlaneUrl = "__UPBERTH_CONTROL_PLANE_URL__"
if ($defaultControlPlaneUrl -eq "__UPBERTH_CONTROL_PLANE_URL__") {
    $defaultControlPlaneUrl = ""
}
if ([string]::IsNullOrWhiteSpace($ControlPlaneUrl)) {
    $ControlPlaneUrl = if (-not [string]::IsNullOrWhiteSpace($env:UPBERTH_CONTROL_PLANE_URL)) {
        $env:UPBERTH_CONTROL_PLANE_URL
    } else {
        $defaultControlPlaneUrl
    }
}
if ([string]::IsNullOrWhiteSpace($ControlPlaneUrl)) {
    throw "Missing Control Plane URL. Pass -ControlPlaneUrl <url> or set UPBERTH_CONTROL_PLANE_URL."
}

function Write-Log([string]$Message) {
    Write-Host "[upberth-node] $Message"
}

$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw "Please run PowerShell as Administrator to install the headless Upberth agent service."
}

if (-not (Get-Command docker -ErrorAction SilentlyContinue)) {
    throw "Docker is required on managed nodes. Install Docker first."
}

$baseDir = Join-Path $env:ProgramData "upberth-agent"
$binDir = Join-Path $baseDir "bin"
$dataDir = Join-Path $baseDir "data"
$targetBin = Join-Path $binDir "upberth-agent.exe"
$envFile = Join-Path $baseDir "agent.env"
$runnerScript = Join-Path $baseDir "run-agent.ps1"
$logFile = Join-Path $baseDir "agent.log"

New-Item -ItemType Directory -Force -Path $binDir, $dataDir | Out-Null

# Stop existing task before replacing binary
$taskName = "UpberthAgent"
$existingTask = Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
if ($existingTask) {
    Write-Log "Stopping existing $taskName task..."
    Stop-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
    Get-Process -Name "upberth-agent" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}

if (-not [string]::IsNullOrWhiteSpace($BinPath)) {
    if (-not (Test-Path $BinPath)) {
        throw "Specified binary not found: $BinPath"
    }
    Copy-Item -Force $BinPath $targetBin
    Write-Log "Using local binary at $targetBin"
} else {
    $asset = "upberth-agent-windows-x86_64.exe"
    $baseUrl = if ($Version -eq "latest") {
        "https://github.com/$Repo/releases/latest/download"
    } else {
        "https://github.com/$Repo/releases/download/$Version"
    }

    $tmpBin = Join-Path $env:TEMP $asset
    $tmpSums = Join-Path $env:TEMP "upberth-SHA256SUMS.txt"

    Write-Log "Downloading $asset ($Version)..."
    Invoke-WebRequest -UseBasicParsing -Uri "$baseUrl/$asset" -OutFile $tmpBin

    try {
        Invoke-WebRequest -UseBasicParsing -Uri "$baseUrl/SHA256SUMS.txt" -OutFile $tmpSums -ErrorAction Stop
        $line = Get-Content $tmpSums | Where-Object { $_ -match "\s$([regex]::Escape($asset))$" } | Select-Object -First 1
        if ($line) {
            $expected = ($line -split '\s+')[0].ToLowerInvariant()
            $actual = (Get-FileHash -Path $tmpBin -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($actual -ne $expected) {
                throw "SHA256 checksum mismatch for $asset!"
            }
            Write-Log "Verified SHA256 checksum."
        }
    } catch {
        if ($_.Exception.Message -like "*checksum mismatch*") { throw }
    } finally {
        Remove-Item -Force -ErrorAction SilentlyContinue $tmpSums
    }

    Move-Item -Force $tmpBin $targetBin
}

$envLines = @(
    "UPBERTH_CONTROL_PLANE_URL=$ControlPlaneUrl"
    "UPBERTH_ENROLL_TOKEN=$Token"
    "UPBERTH_NODE_NAME=$Name"
    "UPBERTH_DATA_DIR=$dataDir"
    "UPBERTH_CADDY_ADMIN_URL=$CaddyAdminUrl"
)
Set-Content -Path $envFile -Value $envLines -Encoding UTF8

# Restrict credentials file to SYSTEM and Administrators only
& icacls $envFile /inheritance:r /grant:r "SYSTEM:F" "Administrators:F" *> $null

$runnerContent = @'
$ErrorActionPreference = "Continue"
$baseDir = Join-Path $env:ProgramData "upberth-agent"
$envFile = Join-Path $baseDir "agent.env"
$bin = Join-Path $baseDir "bin\upberth-agent.exe"
$logFile = Join-Path $baseDir "agent.log"

if (Test-Path $envFile) {
    Get-Content $envFile | ForEach-Object {
        if ($_ -match '^\s*([^#=]+?)=(.*)$') {
            [System.Environment]::SetEnvironmentVariable($matches[1].Trim(), $matches[2].Trim(), "Process")
        }
    }
}

while ($true) {
    & $bin *>> $logFile
    Start-Sleep -Seconds 3
}
'@
Set-Content -Path $runnerScript -Value $runnerContent -Encoding UTF8

$action = New-ScheduledTaskAction -Execute "powershell.exe" -Argument "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$runnerScript`""
$trigger = New-ScheduledTaskTrigger -AtStartup
$principalTask = New-ScheduledTaskPrincipal -UserId "SYSTEM" -LogonType ServiceAccount -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet `
    -AllowStartIfOnBatteries `
    -DontStopIfGoingOnBatteries `
    -StartWhenAvailable `
    -RestartCount 999 `
    -RestartInterval (New-TimeSpan -Minutes 1) `
    -ExecutionTimeLimit ([TimeSpan]::Zero)

Register-ScheduledTask `
    -TaskName $taskName `
    -Action $action `
    -Trigger $trigger `
    -Principal $principalTask `
    -Settings $settings `
    -Description "Upberth Headless Node Agent" `
    -Force | Out-Null

Start-ScheduledTask -TaskName $taskName

Write-Log "upberth-agent installed and started as Scheduled Task '$taskName' (node: $Name)."
Write-Log "Inspect logs with: Get-Content -Wait `"$logFile`""
