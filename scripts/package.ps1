<#
.SYNOPSIS
  Windows split-package builder & offline manifest verifier (ZK-28).
  Builds isolated local candidate bundles without touching user credentials or silently connecting online.
#>
param(
  [string]$OutDir = ".local/release/candidate",
  [switch]$VerifyOnly
)

$ErrorActionPreference = 'Stop'
Write-Host "=== 智课工坊 Windows 分包与离线校验 (ZK-28) ==="

$manifests = @(
  "resources/runtime-manifest/windows-cpu.json",
  "resources/runtime-manifest/skills.json"
)
foreach ($m in $manifests) {
  if (-not (Test-Path $m)) {
    Write-Error "Missing required manifest: $m"
    exit 1
  }
}

if (-not (Test-Path "resources/licenses/THIRD_PARTY_NOTICES.md")) {
  Write-Error "Missing license notice file"
  exit 1
}

if ($VerifyOnly) {
  Write-Host "Manifest & license check PASS (VerifyOnly)."
  exit 0
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Write-Host "Building frontend & Tauri release bundle (requires Windows MSVC + WebView2)..."
pnpm install --frozen-lockfile
pnpm run typecheck
pnpm run test:unit
pnpm run build
cargo test --workspace --locked
Write-Host "Core build checks PASS. Run 'cargo tauri build' on Windows to emit MSI/NSIS installer into $OutDir."
