# Isolated substitution only. No production commands are run.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$mode = ''
$steps = [System.Collections.Generic.List[string]]::new()
function cargo {
    param([Parameter(ValueFromRemainingArguments)]$rest)
    $steps.Add($rest[0])
    if ($mode -eq 'throw' -and $rest[0] -eq 'test') { throw 'synthetic exception' }
    $global:LASTEXITCODE = 0
    if (($mode -eq 'first' -and $rest[0] -eq 'test') -or ($mode -eq 'middle' -and $rest[0] -eq 'clippy')) {
        $global:LASTEXITCODE = 7
    }
    if ($rest[0] -eq 'test') {
        if ($mode -eq 'zero') { 'test result: ok. 0 passed; 0 failed; 0 ignored;' }
        elseif ($mode -eq 'skip') { 'test result: ok. 0 passed; 0 failed; 2 ignored;' }
        elseif ($mode -ne 'stale') { 'test result: ok. 2 passed; 0 failed; 0 ignored;' }
    }
}
function pnpm {
    $steps.Add('unit')
    $global:LASTEXITCODE = 0
    if ($mode -eq 'last') { $global:LASTEXITCODE = 7 }
    if ($mode -eq 'unit-zero') { 'Tests  0 passed (0)' }
    else { 'Tests  2 passed (2)' }
}
foreach ($mode in @('success','first','middle','last','throw','zero','skip','stale','unit-zero')) {
    $steps = [System.Collections.Generic.List[string]]::new()
    $lines = & (Join-Path $root 'scripts/verify.ps1') -Gate G1 6>&1
    $code = $LASTEXITCODE
    $expected = if ($mode -eq 'success') { 0 } else { 1 }
    $expectedSteps = switch ($mode) {
        'success' { 'test,clippy,unit' }
        'middle' { 'test,clippy' }
        'last' { 'test,clippy,unit' }
        'unit-zero' { 'test,clippy,unit' }
        default { 'test' }
    }
    if ($code -ne $expected -or ($steps -join ',') -ne $expectedSteps -or
        (($lines -join "`n") -match 'G1 PASS') -ne ($mode -eq 'success')) {
        throw "SIMULATED case $mode failed: $code / $($steps -join ',')"
    }
    Write-Host "SIMULATED $mode expected=$expected actual=$code steps=$($steps -join ',')"
}
. (Join-Path $root 'scripts/gate-common.ps1')
$rejected = $false
try { Invoke-GateStep 'missing' 'studio-s01-command-that-does-not-exist' @() }
catch { $rejected = $true }
if (-not $rejected) { throw 'Missing command was not rejected' }
Write-Host 'SIMULATED missing command rejected'
exit 0
