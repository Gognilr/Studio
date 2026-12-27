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
    if ($TestKind -eq 'AsrPolicy' -and ($output -notmatch '(?m)^PASS 17 production-comparison cases, independent provenance, and old receipts rejected$' -or [regex]::Matches($output,'(?m)^\{"case":').Count -ne 17)) {
        throw "$Name did not execute all comparison and cache regressions"
    }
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
