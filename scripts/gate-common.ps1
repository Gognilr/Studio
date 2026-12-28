# Fresh, in-memory output only: never consume a previous run's PASS.
function Invoke-GateStep {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][string]$Command,
        [string[]]$Arguments,
        [ValidateSet('None','Rust','Vitest','Browser','SixMedia','AsrPolicy')][string]$TestKind = 'None',
        [switch]$Capture
    )
    $null = Get-Command $Command -ErrorAction Stop
    Write-Host "STEP $Name START"
    # PowerShell can promote stderr from native tools to terminating errors.
    # Keep it as evidence and use the native exit status, not stderr absence.
    $ErrorActionPreference = 'Continue'
    $PSNativeCommandUseErrorActionPreference = $false
    $global:LASTEXITCODE = $null
    $lines = @(& $Command @Arguments 2>&1)
    $code = $LASTEXITCODE
    $lines | ForEach-Object { Write-Host $_ }
    Write-Host "STEP $Name EXIT $code"
    if ($null -eq $code -or $code -ne 0) { throw "$Name did not exit successfully ($code)" }
    $output = ($lines | ForEach-Object { $_.ToString() }) -join "`n"
    # Strip terminal color sequences before reading actual runner summaries.
    $output = $output -replace '\x1b\[[0-9;]*m', ''
    if ($TestKind -eq 'Rust') {
        $summaries = [regex]::Matches($output, 'test result: ok\. (\d+) passed; (\d+) failed;')
        $passed = 0
        foreach ($summary in $summaries) {
            $passed += [int]$summary.Groups[1].Value
            if ([int]$summary.Groups[2].Value -ne 0) { throw "$Name reported failed tests" }
        }
        if ($passed -le 0) { throw "$Name executed no passing tests" }
    }
    if ($TestKind -eq 'Browser' -and $output -notmatch '(?m)^E2E 1 passed:') {throw "$Name executed no browser assertions"}
    if ($TestKind -eq 'SixMedia') { Assert-SixMedia $output }
    if ($TestKind -eq 'AsrPolicy') { Assert-AsrPolicy $Name $output }
    if ($TestKind -eq 'Vitest' -and $output -notmatch '(?m)^\s*Tests\s+[1-9]\d* passed\b') {
        throw "$Name executed no passing tests"
    }
    if ($Capture) { return $output }
}

# Require all original physical-media cases, not merely a successful cargo exit.
function Assert-SixMedia([string]$output) {
        foreach ($case in @('manual_mark_short_scene_runs_real_motion_adapter','source_timed_mark_and_board_change_actual_frames','forked_revision_reuses_only_unchanged_scene_and_keeps_previous_export','two_chapters_real_media_cache_and_cancel','real_chinese_question_and_answer_card','real_media_must_match_a_separate_review_before_export')) {
            if ([regex]::Matches($output,"(?m)^test (?:[A-Za-z0-9_]+::)*$case \.\.\. ok\s*$").Count -ne 1) {throw "Not exactly one successful execution: $case"}
        }
}

# The runner emits these identities only after executing each test, including
# both current and stale/forged receipt checks. A count or PASS alone is not a gate.
function Assert-AsrPolicy([string]$Name,[string]$output) {
    $old = @('F1 exact recorded both failures', 'F1 page Arabic source', 'wrong long single number', 'wrong unit long', 'unit shortened long', 'wrong percentage', 'missing percent', 'wrong decimal', 'wrong amount', 'leading zero', 'identifier', 'unapproved literal number', 'negation missing', 'negation changed', 'critical exact unchanged', 'protected phrase', 'same ambiguous literal', 'R05-01', 'R05-02', 'R05-03', 'R05-04', 'R05-05', 'R05-06', 'R05-07', 'R05-08', 'R05-09', 'R05-10')
    $scoped = @('R2-03-1-short','R2-03-1-long','R2-03-1-reading',
                'R2-03-2-short','R2-03-2-long','R2-03-2-reading',
                'R2-03-3-short','R2-03-3-long','R2-03-3-reading',
                'R2-03-condition-1-short','R2-03-condition-1-long','R2-03-condition-1-reading',
                'R2-03-condition-2-short','R2-03-condition-2-long','R2-03-condition-2-reading',
                'R2-03-unproven-1-short','R2-03-unproven-1-long','R2-03-unproven-1-reading',
                'R2-03-unproven-2-short','R2-03-unproven-2-long','R2-03-unproven-2-reading',
                'R2-03-unproven-3-short','R2-03-unproven-3-long','R2-03-unproven-3-reading',
                'R2-03-unproven-4-short','R2-03-unproven-4-long','R2-03-unproven-4-reading','F1 pending exact page homophone')
    $positive = @('R2-03-control-1-long','R2-03-control-1-reading','R2-03-control-2-long','R2-03-control-2-reading','R2-03-control-3-long','R2-03-control-3-reading')
    $allowed = @('F1 exact recorded both failures','F1 page Arabic source','same ambiguous literal')+$positive
    $records = @([regex]::Matches($output,'(?m)^\{"case":.*$') |
        ForEach-Object { $_.Value | ConvertFrom-Json -ErrorAction Stop })
    if ($records.Count -ne 61 -or [regex]::Matches($output,'(?m)^PASS 61 production-comparison cases, independent provenance, and old receipts rejected$').Count -ne 1) {
        throw "$Name did not execute all comparison and cache regressions"
    }
    foreach ($id in ($old+$scoped+$positive)) {
        $rows = @($records | Where-Object { $_.case -ceq $id })
        if ($rows.Count -ne 1) { throw "$Name missing or repeated ASR case: $id" }
        $row = $rows[0]
        $expect = $allowed -ccontains $id
        if ($row.allow -isnot [bool] -or $row.allow -ne $expect -or
            $row.needs_speech_review -isnot [bool] -or $row.needs_speech_review -eq $expect -or
            $row.critical_flags -isnot [array]) {
            throw "$Name wrong ASR classification: $id"
        }
        if ($scoped -ccontains $id) {
            $flag = if ($id.StartsWith('R2-03-3-') -or $id.StartsWith('R2-03-condition-') -or $id.StartsWith('R2-03-unproven-')) {'action_scope_mismatch'} else {'numeric_or_unit_mismatch'}
            if ($row.critical_flags -cnotcontains $flag) { throw "$Name missing required scoped ASR flag: $id" }
        }
        if ($id -ceq 'F1 pending exact page homophone' -and
            ($row.critical_flags.Count -ne 1 -or $row.raw_phoneme_ratio -ne 1.0 -or $row.phoneme_ratio -ne 1.0)) {
            throw "$Name wrong narrow F1 diagnostic: $id"
        }
        $checks = @('current_guard_verified','forged_guard_refused','current_delivery_matches_decision',
                    'current_provenance_verified','v2_guard_refused','v2_delivery_refused',
                    'v3_guard_refused','v3_delivery_refused','v4_guard_refused','v4_delivery_refused','v5_guard_refused','v5_delivery_refused','unstamped_guard_refused','unstamped_delivery_refused')
        if ($scoped -ccontains $id) { $checks += 'forged_delivery_refused' }
        if ($row.receipt_checks -isnot [array] -or $row.receipt_checks.Count -ne $checks.Count) {
            throw "$Name incomplete cache/receipt checks: $id"
        }
        foreach ($check in $checks) {
            if (@($row.receipt_checks | Where-Object { $_ -ceq $check }).Count -ne 1) {
                throw "$Name missing or repeated cache/receipt check: $id / $check"
            }
        }
    }
    # Verify every original/reading pair against the shared fixture, not just
    # the aggregate summary. Keep the explicit approved-vs-refused partition.
    $fixturePath = Join-Path $PSScriptRoot '../crates/media/tests/fixtures/reading-boundaries.json'
    $pairs = Get-Content -LiteralPath $fixturePath -Raw -Encoding UTF8 | ConvertFrom-Json -NoEnumerate -ErrorAction Stop
    $cross = @([regex]::Matches($output,'(?m)^\{"cross_case":.*$') |
        ForEach-Object { $_.Value | ConvertFrom-Json -ErrorAction Stop })
    if ($pairs.Count -ne 92 -or $cross.Count -ne 92 -or
        [regex]::Matches($output,'(?m)^PASS 92 cross-layer scoped fact pairs$').Count -ne 1) {
        throw "$Name did not execute all cross-layer fact pairs"
    }
    $approved = @(5,6,23,24,26,33,34,35,42,56,57,58,59,60,64,69,70,71,82,83,84,85,86,87,89)
    for ($i=0; $i -lt 92; $i++) {
        $id = 'R2-03-cross-{0:00}' -f ($i+1)
        $rows = @($cross | Where-Object { $_.cross_case -ceq $id })
        if ($rows.Count -ne 1) { throw "$Name missing or repeated cross-layer case: $id" }
        $row = $rows[0]
        $pair = $pairs[$i]
        $expect = $approved -contains ($i+1)
        if ($pair.Count -ne 3 -or $pair[2] -isnot [bool] -or $pair[2] -ne $expect -or
            $row.original -cne $pair[0] -or $row.reading -cne $pair[1]) {
            throw "$Name wrong cross-layer input identity: $id"
        }
        if ($row.allow -isnot [bool] -or $row.allow -ne $expect -or
            $row.critical_flags -isnot [array] -or (($row.critical_flags.Count -eq 0) -ne $expect)) {
            throw "$Name wrong cross-layer classification: $id"
        }
    }
}
