<# Explicit build, not a read-only check or installer. Only inside a disposable approved checkout. #>
param([Parameter(Mandatory)][string]$NewOutput)
$ErrorActionPreference='Stop'
try {
    if (!$IsWindows -or [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR) -or !(Split-Path -IsAbsolute $env:CARGO_TARGET_DIR)) {throw 'Controlled Windows checkout and absolute isolated CARGO_TARGET_DIR required'}
    if (Test-Path -LiteralPath $NewOutput) { throw 'Output must be new' }
    $root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
    Push-Location $root
    foreach ($k in 'FORMAL_WORKER','VOICE_LAYERS','COURSE_INDEX','FRAME_LEASE') {
        if ([Environment]::GetEnvironmentVariable("STUDIO_S12_$k") -notin @($null,'','0')) {throw "Experiment not off: $k"}
    }
    foreach ($k in 'TAURI_CONFIG','RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS','RUSTC_WRAPPER','RUSTC_WORKSPACE_WRAPPER','NODE_OPTIONS') {
        if ([Environment]::GetEnvironmentVariable($k)) {throw "Build override not permitted: $k"}
    }
    $src=& python -I -B scripts/candidate_identity.py source
    if ($LASTEXITCODE -ne 0) {throw 'Cannot identify initial sources'}
    $env:CARGO_NET_OFFLINE='true'
    & pnpm --filter '@studio/desktop' build
    if ($LASTEXITCODE -ne 0) {throw 'Frontend build failed'}
    & cargo build --locked --offline --release -p studio-desktop --features tauri/custom-protocol
    if ($LASTEXITCODE -ne 0) {throw 'Native build failed'}
    $after=& python -I -B scripts/candidate_identity.py source
    if ($LASTEXITCODE -ne 0 -or $src -cne $after) {throw 'Source inputs changed during build'}
    $exe=Get-Item -LiteralPath (Join-Path $env:CARGO_TARGET_DIR 'release/studio-desktop.exe')
    $v=$exe.VersionInfo
    $version=(Get-Content -LiteralPath desktop/src-tauri/tauri.conf.json -Raw | ConvertFrom-Json).version
    if ("$($v.FileMajorPart).$($v.FileMinorPart).$($v.FileBuildPart)" -cne $version -or $v.IsDebug) {throw 'Unexpected on-disk version or debug flag'}
    $out=New-Item -ItemType Directory -Path $NewOutput -ErrorAction Stop
    Copy-Item -LiteralPath $exe.FullName -Destination $out.FullName -ErrorAction Stop
    $h=(Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $stored=(Get-FileHash -LiteralPath (Join-Path $out.FullName 'studio-desktop.exe') -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($stored -cne $h) {throw 'Archived program mismatch'}
    $d=[ordered]@{schema=1;scope='private-engineering-only';source=($src|ConvertFrom-Json);exe=@{bytes=$exe.Length;sha256=$h};services=@();releaseVersion=$version;build='--locked --offline --release -p studio-desktop --features tauri/custom-protocol';experiments=@{formalWorker=$false;voiceLayers=$false;courseIndex=$false;frameLease=$false}}
    $manifest=Join-Path $out.FullName 'private-candidate.json'
    $d|ConvertTo-Json -Depth 10|Set-Content -LiteralPath $manifest -Encoding utf8NoBOM
    Write-Host ('PRIVATE build receipt SHA256 '+(Get-FileHash -LiteralPath $manifest).Hash.ToLowerInvariant())
    Write-Host 'Not installed or launched. Supply this SHA separately to the verifier. No public release.'
    exit 0
} catch { Write-Error -ErrorAction Continue $_; exit 1 }
