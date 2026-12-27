<# Synthetic fault injection. These fake children demonstrate orchestration only, never a real Full gate. #>
$ErrorActionPreference='Stop'
$root=(Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
function Test-Refusal([string]$file,[string[]]$args2,[string]$expected) {
  $text=@(& (Get-Command pwsh).Source -NoProfile -File $file @args2 2>&1)
  $actual=$LASTEXITCODE
  if ($actual -eq 0 -or ($text -join "`n") -notmatch $expected) {throw "Required refusal absent: $file code=$actual pattern=$expected"}
  Write-Host "EXPECTED REFUSAL: $expected / exit=$actual"
}
Test-Refusal (Join-Path $root 'scripts/installed-candidate.ps1') @() 'two genuine installers'
Test-Refusal (Join-Path $root 'scripts/verify.ps1') @('-Gate','Full','-Fixture','Synthetic','-DryRun') 'requires a real synthetic run'
Test-Refusal (Join-Path $root 'scripts/verify.ps1') @('-Gate','Full','-Fixture','Approved') 'requires a real synthetic run'
$paths=@('scripts/verify.ps1','scripts/build-private-candidate.ps1','scripts/private-candidate.ps1','scripts/installed-candidate.ps1')
foreach ($path in $paths) {
    $e=$null; $t=$null
    $null=[Management.Automation.Language.Parser]::ParseFile((Join-Path $root $path),[ref]$t,[ref]$e)
    if ($e.Count) {throw "PowerShell parse error in $path : $($e[0].Message)"}
}
Write-Host 'S13: three real nonzero entry refusals; four scripts parsed. No installation, receipt or real Full success.'

. (Join-Path $root 'scripts/gate-common.ps1')
$names=@('manual_mark_short_scene_runs_real_motion_adapter','source_timed_mark_and_board_change_actual_frames','forked_revision_reuses_only_unchanged_scene_and_keeps_previous_export','two_chapters_real_media_cache_and_cancel','real_chinese_question_and_answer_card','real_media_must_match_a_separate_review_before_export')
$ok=@($names | ForEach-Object {"test synthetic::tests::$_ ... ok"})
Assert-SixMedia ($ok -join "`n")
foreach ($bad in @(
    @{name='no actual tests';lines=@()}
    @{name='one missing';lines=@($ok | Select-Object -Skip 1)}
    @{name='one duplicate';lines=$ok+@($ok[0])}
    @{name='one ignored';lines=@(($ok[0] -replace 'ok$','ignored'))+@($ok|Select-Object -Skip 1)}
)) {
    $refused=$false
    try { Assert-SixMedia ($bad.lines -join "`n") } catch { $refused=$true }
    if (!$refused) { throw "SixMedia accepted fake/invalid output: $($bad.name)" }
    Write-Host "SYNTHETIC SixMedia summary rejected: $($bad.name)"
}
