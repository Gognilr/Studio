# Fresh deterministic comparison output, followed by synthetic gate mutations.
# No inference, model/private media, installation or Full acceptance.
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $root 'scripts/gate-common.ps1')
Push-Location -LiteralPath $root
try {
    $python=Join-Path $root 'engines/TrainingVoiceOffline/runtime/python/python.exe'
    $fresh=Invoke-GateStep 'asr-comparison-policy' $python @('-I','-B','-X','utf8','scripts/tests/s02-asr.py') -TestKind AsrPolicy -Capture
    $lines=[string[]]($fresh -split "`n")
    function Find-Record([string]$pattern) {
        $indices=@(for ($i=0;$i -lt $lines.Count;$i++) {if ($lines[$i] -cmatch $pattern) {$i}})
        if ($indices.Count -ne 1) {throw "Test fixture expected exactly one row: $pattern"}
        return $indices[0]
    }
    $first=Find-Record '^\{"case": "F1 exact recorded both failures",'
    $second=Find-Record '^\{"case": "F1 page Arabic source",'
    $new=Find-Record '^\{"case": "R2-03-2-reading",'
    $condition=Find-Record '^\{"case": "R2-03-condition-2-reading",'
    $unproven=Find-Record '^\{"case": "R2-03-unproven-3-reading",'
    $pendingPage=Find-Record '^\{"case": "F1 pending exact page homophone",'
    $control=Find-Record '^\{"case": "R2-03-control-1-reading",'
    $crossLatest=Find-Record '^\{"cross_case": "R2-03-cross-72",'
    $crossNew=Find-Record '^\{"cross_case": "R2-03-cross-43",'
    $cross=Find-Record '^\{"cross_case": "R2-03-cross-01",'
    $cross2=Find-Record '^\{"cross_case": "R2-03-cross-02",'
    function Synthetic-AsrOutput {
        $global:LASTEXITCODE=$script:syntheticExit
        $script:syntheticRows
    }
    function Expect-Refusal([string]$label,[string[]]$rows,[string]$message,[int]$code=0) {
        $script:syntheticRows=$rows
        $script:syntheticExit=$code
        $failure=$null
        try {
            Invoke-GateStep "synthetic-$label" 'Synthetic-AsrOutput' @() -TestKind AsrPolicy 6>$null
        } catch { $failure=$_.ToString() }
        if (!$failure -or $failure -notmatch $message) {
            throw "Expected refusal absent: $label ($failure)"
        }
        Write-Host "SYNTHETIC refusal: $label"
    }
    Expect-Refusal 'missing-old' @($lines|Where-Object {$_ -cne $lines[$first]}) 'all comparison and cache'
    Expect-Refusal 'missing-new' @($lines|Where-Object {$_ -cne $lines[$new]}) 'all comparison and cache'
    $bad=$lines.Clone();$bad[$second]=$bad[$first]
    Expect-Refusal 'duplicate-old-same-count' $bad 'missing or repeated ASR case'
    $bad=$lines.Clone();$bad[$new]=$bad[$new].Replace('R2-03-2-reading','R2-03-2-wrong')
    Expect-Refusal 'wrong-new-name-same-count' $bad 'missing or repeated ASR case'
    $bad=$lines.Clone();$row=$bad[$new]|ConvertFrom-Json;$row.critical_flags=@();$bad[$new]=$row|ConvertTo-Json -Compress -Depth 10
    Expect-Refusal 'missing-new-critical-flag' $bad 'missing required scoped ASR flag'
    $bad=$lines.Clone();$row=$bad[$first]|ConvertFrom-Json;$row.receipt_checks=@($row.receipt_checks|Where-Object {$_ -cne 'v2_guard_refused'});$bad[$first]=$row|ConvertTo-Json -Compress -Depth 10
    Expect-Refusal 'missing-old-cache-check' $bad 'incomplete cache/receipt checks'
    $bad=$lines.Clone();$row=$bad[$new]|ConvertFrom-Json;$row.receipt_checks=@($row.receipt_checks|ForEach-Object {if ($_ -ceq 'forged_delivery_refused') {'forged_guard_refused'} else {$_}});$bad[$new]=$row|ConvertTo-Json -Compress -Depth 10
    Expect-Refusal 'duplicate-check-same-count' $bad 'missing or repeated cache/receipt check'
    Expect-Refusal 'cross-missing' @($lines|Where-Object {$_ -cne $lines[$cross]}) 'all cross-layer fact pairs'
    $bad=$lines.Clone();$bad[$cross2]=$bad[$cross]
    Expect-Refusal 'cross-duplicate-same-count' $bad 'missing or repeated cross-layer case'
    $bad=$lines.Clone();$row=$bad[$cross]|ConvertFrom-Json;$row.reading='wrong input';$bad[$cross]=$row|ConvertTo-Json -Compress -Depth 10
    Expect-Refusal 'cross-wrong-input' $bad 'wrong cross-layer input identity'
    $bad=$lines.Clone();$row=$bad[$cross]|ConvertFrom-Json;$row.allow=$true;$row.critical_flags=@();$bad[$cross]=$row|ConvertTo-Json -Compress -Depth 10
    Expect-Refusal 'cross-wrong-classification' $bad 'wrong cross-layer classification'
    $bad=$lines.Clone();$row=$bad[$first]|ConvertFrom-Json;$row.needs_speech_review=$true;$bad[$first]=$row|ConvertTo-Json -Compress -Depth 10
    Expect-Refusal 'old-wrong-classification' $bad 'wrong ASR classification'
    Expect-Refusal 'summary-only' @($lines|Where-Object {$_ -cmatch '^PASS '}) 'all comparison and cache'
    Expect-Refusal 'missing-condition' @($lines|Where-Object {$_ -cne $lines[$condition]}) 'all comparison and cache'
    $bad=$lines.Clone();$row=$bad[$condition]|ConvertFrom-Json;$row.receipt_checks=@($row.receipt_checks|Where-Object {$_ -cne 'v4_delivery_refused'});$bad[$condition]=$row|ConvertTo-Json -Compress -Depth 10
    Expect-Refusal 'missing-v4-cache-check' $bad 'incomplete cache/receipt checks'
    Expect-Refusal 'new-cross-missing' @($lines|Where-Object {$_ -cne $lines[$crossNew]}) 'all cross-layer fact pairs'
    Expect-Refusal 'missing-unproven-condition' @($lines|Where-Object {$_ -cne $lines[$unproven]}) 'all comparison and cache'
    $bad=$lines.Clone();$row=$bad[$unproven]|ConvertFrom-Json;$row.receipt_checks=@($row.receipt_checks|Where-Object {$_ -cne 'v5_delivery_refused'});$bad[$unproven]=$row|ConvertTo-Json -Compress -Depth 10
    Expect-Refusal 'missing-v5-cache-check' $bad 'incomplete cache/receipt checks'
    Expect-Refusal 'missing-new-control' @($lines|Where-Object {$_ -cne $lines[$control]}) 'all comparison and cache'
    Expect-Refusal 'missing-marker-free-cross' @($lines|Where-Object {$_ -cne $lines[$crossLatest]}) 'all cross-layer fact pairs'
    $bad=$lines.Clone();$row=$bad[$pendingPage]|ConvertFrom-Json;$row.critical_flags+=@('quantity_scope_mismatch');$bad[$pendingPage]=$row|ConvertTo-Json -Compress -Depth 10
    Expect-Refusal 'unexpected-f1-diagnostic-flag' $bad 'wrong narrow F1 diagnostic'
    Expect-Refusal 'duplicate-cross-summary'   ($lines+@('PASS 92 cross-layer scoped fact pairs')) 'all cross-layer fact pairs'
    Expect-Refusal 'nonzero-with-complete-output' $lines 'did not exit successfully \(7\)' 7
    Expect-Refusal 'fresh-empty-after-success' @() 'all comparison and cache'
    Write-Host 'ASR gate: real deterministic policy passed; 24 synthetic orchestration refusals passed.'
} finally { Pop-Location }
