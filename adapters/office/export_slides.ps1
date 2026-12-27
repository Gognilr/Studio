<#
.SYNOPSIS
  Read-only PowerPoint COM slide exporter for Windows (ZK-10).
  Strictly closes only the presentation opened by this script and never terminates
  unrelated user PowerPoint windows.
#>
param(
  [Parameter(Mandatory=$true)][string]$InputPptx,
  [Parameter(Mandatory=$true)][string]$OutputDir,
  [string]$ExpectedSlideIds,
  [int]$Width = 1920,
  [int]$Height = 1080
)

$ErrorActionPreference = 'Stop'

function Get-StudioSlidePlan($Presentation, [string]$Ids, [int]$MaxWidth, [int]$MaxHeight) {
  $count = [int]$Presentation.Slides.Count
  $expected = @()
  if ($Ids) {
    $expected = @($Ids.Split(','))
    if ($count -ne $expected.Count) { throw "Slide count differs from the snapshot" }
  }
  # Check the full logical order before the first export. Hidden slides remain
  # pages in this inventory; no renumbering against filenames or show ranges.
  for ($i = 1; $i -le $count; $i++) {
    if ($Ids -and [long]$Presentation.Slides.Item($i).SlideID -ne [long]$expected[$i-1]) {
      throw "Slide identity differs from the snapshot at page $i"
    }
  }
  $w = [double]$Presentation.PageSetup.SlideWidth
  $h = [double]$Presentation.PageSetup.SlideHeight
  if ($w -le 0 -or $h -le 0) { throw "Invalid slide dimensions" }
  $scale = [Math]::Min($MaxWidth / $w, $MaxHeight / $h)
  return [pscustomobject]@{
    Count = $count
    Width = [int][Math]::Round($scale * $w)
    Height = [int][Math]::Round($scale * $h)
  }
}

if (-not (Test-Path -LiteralPath $InputPptx -PathType Leaf)) {
  throw "Input PPTX not found"
}
if (Test-Path -LiteralPath $OutputDir) {
  if (Get-ChildItem -LiteralPath $OutputDir -Force | Select-Object -First 1) {
    throw "The export directory must be empty"
  }
}
[IO.Directory]::CreateDirectory($OutputDir) | Out-Null

$ppt = $null
$pres = $null
$ownsPresentation = $false
$initialIdentities = @{}
function Get-StudioPresentationIdentity($Item) {
  $pointer = [Runtime.InteropServices.Marshal]::GetIUnknownForObject($Item)
  try { return $pointer.ToInt64() } finally { [void][Runtime.InteropServices.Marshal]::Release($pointer) }
}
$phaseCode = 31
try {
  $ppt = New-Object -ComObject PowerPoint.Application
  # Open the verified private copy as read-only, untitled and without a window.
  $phaseCode = 32
  foreach ($existing in $ppt.Presentations) {
    $initialIdentities[(Get-StudioPresentationIdentity $existing)] = $true
  }
  $pres = $ppt.Presentations.Open((Resolve-Path -LiteralPath $InputPptx).Path, -1, -1, 0)
  # PowerPoint can return an existing Presentation. Closing that object would close the user's open file.
  $ownsPresentation = -not $initialIdentities.ContainsKey((Get-StudioPresentationIdentity $pres))
  $phaseCode = 33
  $plan = Get-StudioSlidePlan $pres $ExpectedSlideIds $Width $Height
  $phaseCode = 34
  for ($i = 1; $i -le $plan.Count; $i++) {
    $slide = $pres.Slides.Item($i)
    $outFile = Join-Path $OutputDir ("slide_{0:D3}.png" -f $i)
    $slide.Export($outFile, "PNG", $plan.Width, $plan.Height)
  }
  Write-Output ("EXPORTED_SLIDES=" + $plan.Count)
} catch {
  # Only an allowlisted operation class is recorded; never COM messages or document paths.
  exit $phaseCode
} finally {
  # COM can hand us a shared instance, even after New-Object: do not call Quit.
  if ($ownsPresentation -and $null -ne $pres) { $pres.Close() }
}
