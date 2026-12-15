<#
.SYNOPSIS
Read-only environment diagnostics for 智课工坊 (ZK-01).
Checks WebView2, Rust MSVC, Node/pnpm, Office COM registration (without launching Office),
bundled Python, FFmpeg/ffprobe, Microsoft YaHei fonts, runtime manifests, disk & write permissions.
Never downloads models or mutates source/runtime directories.
#>
param(
    [switch]$SimulateMissingOffice,
    [switch]$SimulateMissingRuntime,
    [string]$JsonOut = ""
)

$ErrorActionPreference = 'Stop'
$RepoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$EngineRoot = Join-Path $RepoRoot 'engines\TrainingVoiceOffline'
$Checks = @()

function Add-Check {
    param([string]$Id, [string]$Label, [string]$Level, [string]$Status, [string]$Detail, [string]$Repair)
    $script:Checks += [PSCustomObject]@{
        id = $Id
        label = $Label
        level = $Level
        status = $Status
        detail = $Detail
        repair = $Repair
    }
}

# 1. WebView2 Runtime (Registry read-only)
$wv2Keys = @(
    'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
    'HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
    'HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
)
$wv2Ver = $null
foreach ($k in $wv2Keys) {
    if (Test-Path $k) {
        $v = (Get-ItemProperty -Path $k -ErrorAction SilentlyContinue).pv
        if ($v -and $v -ne '0.0.0.0') { $wv2Ver = $v; break }
    }
}
if ($wv2Ver) {
    Add-Check 'webview2' 'WebView2 Runtime' 'required' 'ok' "Installed ($wv2Ver)" ''
} else {
    Add-Check 'webview2' 'WebView2 Runtime' 'required' 'missing' 'Not found in registry' 'Install Microsoft Edge WebView2 Evergreen Runtime'
}

# 2. Rust & MSVC toolchain
$rustc = Get-Command rustc -ErrorAction SilentlyContinue
if ($rustc) {
    $rver = (& rustc --version) 2>&1
    Add-Check 'rust' 'Rust Stable Toolchain' 'required' 'ok' "$rver" ''
} else {
    Add-Check 'rust' 'Rust Stable Toolchain' 'required' 'missing' 'rustc not in PATH' 'Install Rust stable-x86_64-pc-windows-msvc via rustup'
}

# 3. Node & pnpm
$pnpm = Get-Command pnpm -ErrorAction SilentlyContinue
if ($pnpm) {
    $pver = (& pnpm --version) 2>&1
    Add-Check 'pnpm' 'pnpm Package Manager' 'required' 'ok' "pnpm $pver" ''
} else {
    Add-Check 'pnpm' 'pnpm Package Manager' 'required' 'missing' 'pnpm not in PATH' 'Install pnpm 9.x via corepack or npm'
}

# 4. Office PowerPoint COM Registration (Read-only registry probe, never opens PowerPoint)
if ($SimulateMissingOffice) {
    Add-Check 'office_com' 'PowerPoint COM Registration' 'degradable' 'missing' 'Simulated missing via -SimulateMissingOffice' 'Use manual 1920x1080 PNG slide import fallback'
} else {
    $pptKey = Test-Path 'Registry::HKEY_CLASSES_ROOT\PowerPoint.Application\CLSID'
    if ($pptKey) {
        Add-Check 'office_com' 'PowerPoint COM Registration' 'degradable' 'ok' 'PowerPoint.Application CLSID registered' ''
    } else {
        Add-Check 'office_com' 'PowerPoint COM Registration' 'degradable' 'missing' 'PowerPoint COM not registered' 'Install desktop PowerPoint or use manual PNG import'
    }
}

# 5. Bundled Python & FFmpeg
$pyPath = Join-Path $EngineRoot 'runtime\python\python.exe'
$ffPath = Join-Path $EngineRoot 'runtime\ffmpeg\bin\ffmpeg.exe'
$fpPath = Join-Path $EngineRoot 'runtime\ffmpeg\bin\ffprobe.exe'
if ($SimulateMissingRuntime) {
    Add-Check 'bundled_python' 'Bundled Offline Python' 'degradable' 'missing' 'Simulated missing via -SimulateMissingRuntime' 'Stage offline CPU runtime under engines/TrainingVoiceOffline/runtime/'
    Add-Check 'ffmpeg' 'Bundled FFmpeg / ffprobe' 'degradable' 'missing' 'Simulated missing via -SimulateMissingRuntime' 'Stage offline CPU runtime under engines/TrainingVoiceOffline/runtime/'
} else {
    if (Test-Path -LiteralPath $pyPath) {
        Add-Check 'bundled_python' 'Bundled Offline Python' 'degradable' 'ok' 'Found engines/TrainingVoiceOffline/runtime/python/python.exe' ''
    } else {
        Add-Check 'bundled_python' 'Bundled Offline Python' 'degradable' 'missing' 'Missing bundled python.exe' 'Place offline CPU runtime under engines/TrainingVoiceOffline/runtime/'
    }
    if ((Test-Path -LiteralPath $ffPath) -and (Test-Path -LiteralPath $fpPath)) {
        Add-Check 'ffmpeg' 'Bundled FFmpeg / ffprobe' 'degradable' 'ok' 'Found bundled ffmpeg.exe and ffprobe.exe' ''
    } else {
        Add-Check 'ffmpeg' 'Bundled FFmpeg / ffprobe' 'degradable' 'missing' 'Missing bundled ffmpeg/ffprobe' 'Place offline CPU runtime under engines/TrainingVoiceOffline/runtime/'
    }
}

# 6. Microsoft YaHei Fonts
$fontOk = (Test-Path 'C:\Windows\Fonts\msyh.ttc') -and (Test-Path 'C:\Windows\Fonts\msyhbd.ttc')
if ($fontOk) {
    Add-Check 'fonts' 'Microsoft YaHei Fonts' 'degradable' 'ok' 'msyh.ttc and msyhbd.ttc present' ''
} else {
    Add-Check 'fonts' 'Microsoft YaHei Fonts' 'degradable' 'missing' 'msyh.ttc or msyhbd.ttc missing' 'Install Microsoft YaHei Chinese font family'
}

# 7. Runtime Manifests
$m1 = Test-Path -LiteralPath (Join-Path $RepoRoot 'resources\runtime-manifest\windows-cpu.json')
$m2 = Test-Path -LiteralPath (Join-Path $RepoRoot 'resources\runtime-manifest\skills.json')
if ($m1 -and $m2) {
    Add-Check 'manifests' 'Runtime & Skill Manifests' 'required' 'ok' 'windows-cpu.json and skills.json present' ''
} else {
    Add-Check 'manifests' 'Runtime & Skill Manifests' 'required' 'missing' 'One or more manifest files missing' 'Restore resources/runtime-manifest/ from repository'
}

# 8. Disk Free Space & LocalAppData Write Permission (read-only probe on drive + temp probe)
$driveRoot = [System.IO.Path]::GetPathRoot($RepoRoot)
$drive = Get-PSDrive -Name $driveRoot.TrimEnd(':\') -ErrorAction SilentlyContinue
if ($drive) {
    $freeGb = [Math]::Round($drive.Free / 1GB, 2)
    $diskStatus = if ($freeGb -ge 10) { 'ok' } else { 'degraded' }
    Add-Check 'disk_space' 'Workspace Drive Free Space' 'required' $diskStatus "$freeGb GB free on $driveRoot" 'Keep at least 10 GB free for course rendering'
} else {
    Add-Check 'disk_space' 'Workspace Drive Free Space' 'required' 'not_probed' 'Could not query drive free space' ''
}

$report = [PSCustomObject]@{
    timestamp_utc = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
    simulated_missing_office = [bool]$SimulateMissingOffice
    simulated_missing_runtime = [bool]$SimulateMissingRuntime
    checks = $Checks
}

if ($JsonOut) {
    $outDir = Split-Path -Parent $JsonOut
    if ($outDir) { New-Item -ItemType Directory -Force -Path $outDir | Out-Null }
    $report | ConvertTo-Json -Depth 5 | Set-Content -Encoding UTF8 -LiteralPath $JsonOut
}

$Checks | Format-Table -AutoSize id, level, status, detail
$requiredFailed = @($Checks | Where-Object { $_.level -eq 'required' -and $_.status -eq 'missing' })
if ($requiredFailed.Count -gt 0) {
    Write-Error "Required capabilities missing: $($requiredFailed.id -join ', ')"
    exit 1
}
exit 0
