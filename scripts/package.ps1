<# Verify installed material only. Never build, copy, or sign an artifact here. #>
param(
  [string]$OutDir = ".local/release/candidate",
  [ValidateSet('internal','customer')][string]$Target='internal',
  [string]$InstallRoot=(Split-Path -Parent $PSScriptRoot),
  [switch]$VerifyOnly
)
$ErrorActionPreference='Stop'
if (-not $VerifyOnly) { Write-Warning '成品复核待 R06；未创建组包'; exit 2 }
# Default is the offline installation itself, not PATH, CWD, or a project setting.
# PowerShell must validate the release-pinned full tree first, including libraries.
. (Join-Path $PSScriptRoot 'runtime-bootstrap.ps1')
try { $exe=Resolve-VerifiedPython $InstallRoot } catch {
  Write-Warning ("{0}: {1}; no verified interpreter, no output. 成品复核待 R06" -f $Target,$_.Exception.Message)
  exit 1
}
# -I excludes ambient modules; insert only this trusted verifier's own directory.
$run='import runpy,sys; from pathlib import Path; p=Path(sys.argv.pop(1)).resolve(); sys.path.insert(0,str(p.parent)); sys.argv[0]=str(p); runpy.run_path(str(p),run_name="__main__")'
& $exe -I -B -X utf8 -c $run (Join-Path $PSScriptRoot 'bundle_provenance.py') --target $Target --install-root $InstallRoot --physical
$code=$LASTEXITCODE
& $exe -I -B -X utf8 -c $run (Join-Path $PSScriptRoot 'verify_artifact.py') --target $Target --install-root $InstallRoot
$artifact=$LASTEXITCODE
if ($code -ne 0) { exit $code }
if ($artifact -ne 0) { exit $artifact }
Write-Output 'Verified inventory and reviewed product descriptor; verification only, no publication'
exit 0
