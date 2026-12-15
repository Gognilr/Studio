<#
.SYNOPSIS
  Read-only PowerPoint COM slide exporter for Windows (ZK-10).
  Strictly closes only the presentation opened by this script and never terminates
  unrelated user PowerPoint windows.
#>
param(
  [Parameter(Mandatory=$true)][string]$InputPptx,
  [Parameter(Mandatory=$true)][string]$OutputDir,
  [int]$Width = 1920,
  [int]$Height = 1080
)

$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $InputPptx)) {
  Write-Error "Input PPTX not found: $InputPptx"
  exit 2
}
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null

$ppt = $null
$pres = $null
$createdNewApp = $false
try {
  try {
    $ppt = [Runtime.InteropServices.Marshal]::GetActiveObject("PowerPoint.Application")
  } catch {
    $ppt = New-Object -ComObject PowerPoint.Application
    $createdNewApp = $true
  }

  # ReadOnly = msoTrue (-1), Untitled = msoFalse (0), WithWindow = msoFalse (0)
  $pres = $ppt.Presentations.Open((Resolve-Path $InputPptx).Path, -1, 0, 0)
  $count = $pres.Slides.Count
  for ($i = 1; $i -le $count; $i++) {
    $slide = $pres.Slides.Item($i)
    $outFile = Join-Path $OutputDir ("slide_{0:D3}.png" -f $i)
    $slide.Export($outFile, "PNG", $Width, $Height)
  }
  Write-Output ("EXPORTED_SLIDES=" + $count)
} finally {
  if ($pres -ne $null) { $pres.Close() }
  if ($createdNewApp -and $ppt -ne $null -and $ppt.Presentations.Count -eq 0) {
    $ppt.Quit()
  }
}
