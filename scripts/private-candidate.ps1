<# Read-only. Never builds, installs, launches, signs, uploads, or grants distribution rights. #>
param([Parameter(Mandatory)][string]$Descriptor,[Parameter(Mandatory)][string]$ExpectedSha,
      [Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$RuntimeRoot)
$ErrorActionPreference='Stop'
try {
    if (!$IsWindows) { throw 'Windows PE/version and physical runtime checks require Windows.' }
    $Exe=(Resolve-Path -LiteralPath $Exe).Path
    $Descriptor=(Resolve-Path -LiteralPath $Descriptor).Path
    $RuntimeRoot=(Resolve-Path -LiteralPath $RuntimeRoot).Path
    foreach ($k in 'FORMAL_WORKER','VOICE_LAYERS','COURSE_INDEX','FRAME_LEASE') {
        if ([Environment]::GetEnvironmentVariable("STUDIO_S12_$k") -notin @($null,'','0')) { throw "Experimental option is not off: $k" }
    }
    & python -I -B (Join-Path $PSScriptRoot 'candidate_identity.py') private $Descriptor $ExpectedSha $Exe
    if ($LASTEXITCODE -ne 0) { throw 'Candidate identity refused' }
    $d=Get-Content -LiteralPath $Descriptor -Raw | ConvertFrom-Json
    $v=(Get-Item -LiteralPath $Exe).VersionInfo
    if ($null -eq $v -or "$($v.FileMajorPart).$($v.FileMinorPart).$($v.FileBuildPart)" -cne $d.releaseVersion -or $v.IsDebug) {throw 'On-disk Windows file version or debug flag differs'}
    & python -I -B (Join-Path $PSScriptRoot 'verify_runtime.py') --install-root $RuntimeRoot
    if ($LASTEXITCODE -ne 0) { throw 'Separate physical runtime refused' }
    Write-Host 'PRIVATE engineering identity, Windows file version, and separate runtime bytes match; not an installer, launch, rollback, signature or external approval.'
    exit 0
} catch {Write-Error -ErrorAction Continue $_; exit 1}
