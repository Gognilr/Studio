param([Parameter(Mandatory=$true)][string]$Course)
$ErrorActionPreference = 'Stop'
$taskRoot = (Resolve-Path -LiteralPath $Course).Path
$taskDeck = $null
$taskApp = New-Object -ComObject PowerPoint.Application
try {
    $taskDeck = $taskApp.Presentations.Open((Join-Path $taskRoot 'source\training.pptx'), $true, $false, $false)
    $taskDest = Join-Path $taskRoot 'slides'
    New-Item -ItemType Directory -Path $taskDest -Force | Out-Null
    $taskWidth = $taskDeck.PageSetup.SlideWidth
    $taskHeight = $taskDeck.PageSetup.SlideHeight
    $taskScale = [Math]::Min(1920/$taskWidth,1080/$taskHeight)
    for ($taskI=1; $taskI -le $taskDeck.Slides.Count; $taskI++) {
        $taskDeck.Slides.Item($taskI).Export((Join-Path $taskDest ('raw_{0:000}.png' -f $taskI)), 'PNG', [int]($taskWidth*$taskScale), [int]($taskHeight*$taskScale))
    }
} finally {
    if ($null -ne $taskDeck) { $taskDeck.Close(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($taskDeck) }
    # PowerPoint may share an existing user session. Never quit the application.
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($taskApp)
}
$taskProfile = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $taskRoot 'course.json') | ConvertFrom-Json
$taskEnv = Get-Content -Raw -Encoding UTF8 $taskProfile.profile | ConvertFrom-Json
& $taskEnv.python (Join-Path $PSScriptRoot 'course.py') normalize-slides --out $taskRoot
if ($LASTEXITCODE -ne 0) { throw 'Slide normalization failed' }
