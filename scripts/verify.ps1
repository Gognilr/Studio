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
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
$RepoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
Push-Location $RepoRoot
try {
    switch ($Gate) {
        'G0' {
            & "$PSScriptRoot\doctor.ps1"
            cargo fmt --all -- --check
            cargo check --workspace --locked
            pnpm install --frozen-lockfile
            pnpm run typecheck
            pnpm run build
            Write-Host 'G0 PASS'
        }
        'G1' {
            cargo test --workspace --locked
            cargo clippy --workspace --all-targets --locked -- -D warnings
            pnpm run test:unit
            Write-Host 'G1 PASS'
        }
        'UI' {
            Write-Warning 'NOT_RUN: UI gate (V04/V05) is scheduled for M1 (ZK-05..ZK-08).'
            exit 2
        }
        'Engine' {
            Write-Warning 'NOT_RUN: Engine gate (V06..V11) is scheduled for M2 (ZK-09..ZK-14).'
            exit 2
        }
        'Full' {
            Write-Warning 'NOT_RUN: Full candidate gate is scheduled for M5 (ZK-26..ZK-30).'
            exit 2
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
} finally {
    Pop-Location
}
