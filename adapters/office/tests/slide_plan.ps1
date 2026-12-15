# Synthetic PowerPoint objects only. Extract the pure planning function without
# ever running the COM adapter, opening a document or touching an Office window.
$ErrorActionPreference = 'Stop'
$tokens = $null
$errors = $null
$file = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\export_slides.ps1')).Path
$ast = [Management.Automation.Language.Parser]::ParseFile($file, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw $errors[0] }
$fn = $ast.Find({
  param($node)
  $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Get-StudioSlidePlan'
}, $true)
if ($null -eq $fn) { throw 'Missing slide plan' }
. ([scriptblock]::Create($fn.Extent.Text))

$slides = [pscustomobject]@{ Count = 2; Ids = @(822, 263) }
$slides | Add-Member -MemberType ScriptMethod -Name Item -Value {
  param([int]$Page)
  return [pscustomobject]@{ SlideID = $this.Ids[$Page-1] }
}
$pres = [pscustomobject]@{
  Slides = $slides
  PageSetup = [pscustomobject]@{ SlideWidth = 720; SlideHeight = 540 }
}
$plan = Get-StudioSlidePlan $pres '822,263' 1920 1080
if ($plan.Width -ne 1440 -or $plan.Height -ne 1080 -or $plan.Count -ne 2) { throw '4:3 distorted' }
$pres.PageSetup.SlideWidth = 960
$plan = Get-StudioSlidePlan $pres '822,263' 1920 1080
if ($plan.Width -ne 1920 -or $plan.Height -ne 1080) { throw '16:9 distorted' }
foreach ($ids in @('263,822', '822', '822,822')) {
  $refused = $false
  try { Get-StudioSlidePlan $pres $ids 1920 1080 | Out-Null } catch { $refused = $true }
  if (-not $refused) { throw "Unexpected acceptance: $ids" }
}
Write-Output 'PASS: 4:3, 16:9, order mismatch, count mismatch, ID mismatch (synthetic objects, no Office)'
