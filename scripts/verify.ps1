<#
.SYNOPSIS
Incremental verification gate runner matching RustStudio-Plan/spec/QA.md.
Never reports unimplemented gates as PASS.
#>
param(
    [ValidateSet('G0', 'G1', 'UI', 'Engine', 'Full', 'Field')]
    [string]$Gate = 'G0',
    [ValidateSet('Synthetic', 'Approved')]
    [string]$Fixture = 'Synthetic',
    [switch]$DryRun,
    [string]$CandidateInstallRoot = $env:STUDIO_S13_INSTALL_ROOT,
    [string]$PreviousInstaller = $env:STUDIO_S13_PREVIOUS_INSTALLER,
    [string]$CurrentInstaller = $env:STUDIO_S13_CURRENT_INSTALLER,
    [string]$Handoff = $env:STUDIO_S13_HANDOFF,
    [string]$HandoffSha = $env:STUDIO_S13_HANDOFF_SHA
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'gate-common.ps1')
$runId = [guid]::NewGuid().ToString('N')
Write-Host "RUN $Gate $runId"
$RepoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$transcriptActive=$false
$fullDir=$null
Push-Location $RepoRoot
try {
    switch ($Gate) {
        'G0' {
            Invoke-GateStep 'doctor' 'pwsh' @('-NoProfile','-File',(Join-Path $PSScriptRoot 'doctor.ps1'))
            Invoke-GateStep 'fmt' 'cargo' @('fmt','--all','--','--check')
            Invoke-GateStep 'check' 'cargo' @('check','--workspace','--locked')
            Invoke-GateStep 'dependencies' 'pnpm' @('install','--frozen-lockfile','--prod=false')
            Invoke-GateStep 'typecheck' 'pnpm' @('run','typecheck')
            Invoke-GateStep 'build' 'pnpm' @('run','build')
            Write-Host 'G0 PASS'
        }
        'G1' {
            Invoke-GateStep 'rust-tests' 'cargo' @('test','--workspace','--locked','--no-fail-fast') -TestKind Rust
            Invoke-GateStep 'clippy' 'cargo' @('clippy','--workspace','--all-targets','--locked','--','-D','warnings')
            Invoke-GateStep 'unit-tests' 'pnpm' @('run','test:unit') -TestKind Vitest
            Write-Host 'G1 PASS'
        }
        'UI' {
            if ($Fixture -ne 'Synthetic' -or $DryRun) {throw 'UI gate requires actual synthetic execution'}
            Invoke-GateStep 'browser' 'pnpm' @('run','test:e2e') -TestKind Browser
            Write-Host 'UI browser PASS (WebView2, IME and screen reader not covered)'
        }
        'Engine' {
            if (!$IsWindows -or $Fixture -ne 'Synthetic' -or $DryRun) {throw 'Engine requires a controlled Windows machine and synthetic inputs'}
            $root = Join-Path $RepoRoot 'engines/TrainingVoiceOffline/runtime'
            $env:STUDIO_TEST_PYTHON=Join-Path $root 'python/python.exe'
            $env:STUDIO_TEST_FFMPEG=Join-Path $root 'ffmpeg/bin/ffmpeg.exe'
            $env:STUDIO_TEST_FFPROBE=Join-Path $root 'ffmpeg/bin/ffprobe.exe'
            $env:STUDIO_TEST_FONT=Join-Path $env:WINDIR 'Fonts/msyh.ttc'
            $env:STUDIO_TEST_BOLD_FONT=Join-Path $env:WINDIR 'Fonts/msyhbd.ttc'
            foreach ($file in @($env:STUDIO_TEST_PYTHON,$env:STUDIO_TEST_FFMPEG,$env:STUDIO_TEST_FFPROBE,$env:STUDIO_TEST_FONT,$env:STUDIO_TEST_BOLD_FONT)) {
                if (!(Test-Path -LiteralPath $file -PathType Leaf)) {throw 'Missing required pinned media resource or font'}
            }
            Invoke-GateStep 'manifest' 'python' @('-I','-B','scripts/verify_runtime.py')
            Invoke-GateStep 'asr-comparison-policy' $env:STUDIO_TEST_PYTHON @('-I','-B','-X','utf8','scripts/tests/s02-asr.py') -TestKind AsrPolicy
            # Keep S12 long-course benchmarks and real voice fixtures on their separately approved cards.
            # Run every mandatory native case exactly once; no unrelated --ignored sweep.
            $cases=@(
                @{package='studio-desktop';target=@('--lib');test='render_inputs::tests::manual_mark_short_scene_runs_real_motion_adapter'}
                @{package='studio-media';target=@('--lib');test='motion::tests::source_timed_mark_and_board_change_actual_frames'}
                @{package='studio-media';target=@('--lib');test='native_render::tests::forked_revision_reuses_only_unchanged_scene_and_keeps_previous_export'}
                @{package='studio-media';target=@('--lib');test='native_render::tests::two_chapters_real_media_cache_and_cancel'}
                @{package='studio-media';target=@('--lib');test='quiz_card::tests::real_chinese_question_and_answer_card'}
                @{package='studio-export';target=@('--test','native_delivery');test='real_media_must_match_a_separate_review_before_export'}
            )
            $mediaOutput=@(foreach($case in $cases) {
                $argv=@('test','--locked','-p',$case.package)+$case.target+@($case.test,'--','--ignored','--exact','--test-threads=1')
                Invoke-GateStep ("physical-media/"+$case.test) 'cargo' $argv -TestKind Rust -Capture
            })
            Assert-SixMedia ($mediaOutput -join "`n")
            $env:STUDIO_S02_F1_FULL='1'
            $testVoice = if ($env:STUDIO_S02_TEST_REFERENCE -eq 'windows-system-current-test-only') {'offline_f1_two_paragraphs_with_windows_system_reference'} else {'offline_f1_two_paragraphs_with_synthetic_vowels'}
            Invoke-GateStep 'actual-synthetic-tts' 'cargo' @('test','--locked','-p','studio-engine','--test','s02_controlled_course',$testVoice,'--','--ignored','--exact','--nocapture') -TestKind Rust
            Invoke-GateStep 'worker-lock-receipt' 'cargo' @('test','--locked','-p','studio-engine','--test','engine_suite','managed_runner_executes_fixture_worker_and_enforces_receipt_and_lock','--','--exact') -TestKind Rust
            Write-Host 'Engine scoped PASS: six physical media, actual synthetic F1 and worker receipt/lock; never field sign-off.'
        }
        'Full' {
            $fullDir=Join-Path $RepoRoot ".local/evidence/S13/full-$runId"
            if (Test-Path -LiteralPath $fullDir) {throw 'Duplicate evidence run'}
            $null=New-Item -ItemType Directory -Path $fullDir -ErrorAction Stop
            Start-Transcript -LiteralPath (Join-Path $fullDir 'run.log') -NoClobber | Out-Null
            $transcriptActive=$true
            if ($DryRun -or $Fixture -ne 'Synthetic') {throw 'Full requires a real synthetic run; Field/DryRun is not a substitute'}
            if (!$IsWindows) {throw 'Full installation acceptance requires isolated Windows'}
            if (!$CandidateInstallRoot -or !$PreviousInstaller -or !$CurrentInstaller -or !$Handoff -or !$HandoffSha) {throw 'BLOCKED: actual installed root, N/N-1 genuine installers and independently reviewed handoff SHA missing; no heavy gates run'}
            # Read-only qualification first. No tests, installs or network activity for a missing candidate.
            $check=@('-NoProfile','-File',(Join-Path $PSScriptRoot 'installed-candidate.ps1'),'-InstallRoot',$CandidateInstallRoot,'-Previous',$PreviousInstaller,'-Current',$CurrentInstaller,'-Handoff',$Handoff,'-ExpectedSha',$HandoffSha)
            Invoke-GateStep 'existing-installation-and-rollback-inputs' 'pwsh' $check
            $before=& python -I -B scripts/candidate_identity.py source
            if ($LASTEXITCODE -ne 0) {throw 'Missing source identity'}
            $env:CARGO_NET_OFFLINE='true'
            $env:npm_config_offline='true'
            foreach ($child in @('G0','G1','UI','Engine')) {
                Invoke-GateStep "current-$child" 'pwsh' @('-NoProfile','-File',$PSCommandPath,'-Gate',$child,'-Fixture','Synthetic')
            }
            Invoke-GateStep 'physical-S03-reverse-inventory' 'pwsh' @('-NoProfile','-File',(Join-Path $PSScriptRoot 'package.ps1'),'-Target','internal','-InstallRoot',$CandidateInstallRoot,'-VerifyOnly')
            # Use the installed, just-verified pinned tools rather than PATH or a received executable.
            $d=Get-Content -LiteralPath $Handoff -Raw|ConvertFrom-Json
            $movie=Join-Path (Split-Path -Parent (Resolve-Path -LiteralPath $Handoff).Path) 'synthetic-short-course.mp4'
            if ($d.shortCourse.name -cne 'synthetic-short-course.mp4' -or $d.shortCourse.fixture -cne 'F1' -or
                !$d.shortCourse.sha256 -or $d.shortCourse.tree -cne $d.tree -or $d.shortCourse.exe -cne $d.exe.sha256 -or
                (Get-Item -LiteralPath $movie).Length -ne $d.shortCourse.bytes -or (Get-FileHash -LiteralPath $movie).Hash.ToLowerInvariant() -cne $d.shortCourse.sha256) {throw 'Unbound short-course artifact'}
            $ff=Join-Path $CandidateInstallRoot 'engines/TrainingVoiceOffline/runtime/ffmpeg/bin/ffmpeg.exe'
            Invoke-GateStep 'decode-every-short-course-audio-and-video-packet' $ff @('-nostdin','-v','error','-xerror','-protocol_whitelist','file','-f','mov','-i',$movie,'-map','0:v:0','-map','0:a:0','-f','null','-')
            Invoke-GateStep 'recheck-installed-bytes-after-gates' 'pwsh' $check
            $after=& python -I -B scripts/candidate_identity.py source
            if ($LASTEXITCODE -ne 0 -or $before -cne $after) {throw 'Sources changed during Full'}
            Set-Content -LiteralPath (Join-Path $fullDir 'exit.txt') -Value '0'
            Write-Host 'Full gates passed on one installation; not publication or human signoff.'
        }
        'Field' {
            if ($DryRun) {
                Write-Host "DRY_RUN Field gate ($Fixture): no external network or personal media invoked."
                exit 0
            }
            Write-Warning 'BLOCKED: Field gate requires explicit user authorization.'
            exit 2
        }
    }
} catch {
    if ($fullDir -and $transcriptActive) {Set-Content -LiteralPath (Join-Path $fullDir 'exit.txt') -Value '1'}
    Write-Host "FAIL $Gate $runId : $_"
    exit 1
} finally {
    if ($transcriptActive) {Stop-Transcript|Out-Null}
    Pop-Location
}

exit 0
