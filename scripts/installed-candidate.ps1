<# Read-only, no custom installer execution. Only the internal signed installation channel. #>
param([string]$InstallRoot,[string]$Previous,[string]$Current,[string]$Handoff,[string]$ExpectedSha)
$ErrorActionPreference='Stop'
try {
    if (!$IsWindows -or !$InstallRoot -or !$Previous -or !$Current -or !$Handoff -or $ExpectedSha -notmatch '^[0-9a-fA-F]{64}$') {throw 'BLOCKED: Windows + current installed root + two genuine installers + separately pinned independent trial receipt required'}
    $InstallRoot=(Resolve-Path -LiteralPath $InstallRoot).Path
    $Handoff=(Resolve-Path -LiteralPath $Handoff).Path
    function Hash([string]$p) {(Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLowerInvariant()}
    if ((Hash $Handoff) -cne $ExpectedSha.ToLowerInvariant()) {throw 'Unrecognized handoff'}
    $d=Get-Content -LiteralPath $Handoff -Raw | ConvertFrom-Json
    if ($d.schema -ne 1 -or $d.scope -cne 'installed-windows-internal' -or $d.current.version -eq $d.previous.version) {throw 'Wrong handoff scope/versions'}
    $root=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
    $src=& python -I -B (Join-Path $PSScriptRoot 'candidate_identity.py') source
    if ($LASTEXITCODE -ne 0 -or !$src) {throw 'Missing source identity'}
    $state=$src|ConvertFrom-Json
    if ($state.tree -cne $d.tree -or $state.head -cne $d.head) {throw 'Different current worktree or base'}
    $expectedVersion=(Get-Content -LiteralPath (Join-Path $root 'desktop/src-tauri/tauri.conf.json') -Raw|ConvertFrom-Json).version
    if ($d.current.version -cne $expectedVersion -or [Version]$d.previous.version -ge [Version]$d.current.version) {throw 'Target or predecessor version mismatch'}
    foreach ($entry in @(@{path=$Previous;record=$d.previous},@{path=$Current;record=$d.current})) {
        $f=Get-Item -LiteralPath $entry.path
        if ($f.Extension -notin @('.msi','.exe') -or $f.Length -le 0 -or $f.Length -ne $entry.record.bytes -or (Hash $f.FullName) -cne $entry.record.sha256) {throw 'Installer material differs'}
        if ((Get-AuthenticodeSignature -LiteralPath $f.FullName).Status -ne 'Valid') {throw 'Signed internal installer check failed'}
    }
    if ($d.current.sha256 -eq $d.previous.sha256) {throw 'N and N-1 same bytes'}
    $exe=Get-Item -LiteralPath (Join-Path $InstallRoot 'studio-desktop.exe')
    $ver=$exe.VersionInfo
    if ($exe.Length -ne $d.exe.bytes -or (Hash $exe.FullName) -cne $d.exe.sha256 -or "$($ver.FileMajorPart).$($ver.FileMinorPart).$($ver.FileBuildPart)" -cne $expectedVersion -or $ver.IsDebug) {throw 'Installed binary bytes, version or build differ'}
    $uninst=@('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*')
    $found=@(Get-ItemProperty $uninst -ErrorAction SilentlyContinue|Where-Object {$_.DisplayVersion -eq $expectedVersion -and $_.InstallLocation -and (($_.InstallLocation).TrimEnd('\') -eq $InstallRoot.TrimEnd('\'))})
    if ($found.Count -ne 1) {throw 'Exactly one actual registered installation in requested root required'}
    # Independently reviewed, candidate-bound trace, not a self-declared PASS field.
    $here=Split-Path -Parent $Handoff
    foreach ($step in 'clean-install','standard-user-launch','short-course-full-decode','upgrade','rollback','restored-current') {
        $r=$d.trials.$step
        if (!$r -or $r.exit -isnot [ValueType] -or "$($r.exit)" -cne '0' -or $r.current -cne $d.current.sha256 -or $r.previous -cne $d.previous.sha256 -or $r.exe -cne $d.exe.sha256 -or $r.tree -cne $d.tree -or $r.file -cne "$step.log") {throw "Absent, stale or failing trial: $step"}
        $e=Get-Item -LiteralPath (Join-Path $here "$step.log")
        if ($e.Length -le 0 -or (Hash $e.FullName) -cne $r.sha256) {throw "Changed or missing $step log"}
    }
    $trust=Get-Content -LiteralPath (Join-Path $root 'resources/licenses/artifact-trust.json') -Raw|ConvertFrom-Json
    if (!$trust.targets.internal.signing_receipt) {throw 'Internal installation descriptor not registered by existing release authority'}
    Write-Host 'Actual installed registration, N/N-1 materials, reviewed candidate-bound independent trial logs verified; no installer executed by this read-only check.'
    exit 0
} catch {Write-Error -ErrorAction Continue $_;exit 1}
