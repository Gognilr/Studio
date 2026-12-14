# Only in-memory fakes. No COM instance is created, no user's files are touched.
param([string]$Scripts=(Join-Path $PSScriptRoot '../../project/skills/training-video-producer/scripts'))
$ErrorActionPreference='Stop'
$path=(Resolve-Path (Join-Path $Scripts 'export_slides.ps1')).Path
$tokens=$null
$errors=$null
[void][System.Management.Automation.Language.Parser]::ParseFile($path,[ref]$tokens,[ref]$errors)
if ($errors.Count) { throw $errors[0] }
$source=Get-Content -Raw -LiteralPath $path -Encoding UTF8
$mock=$source.Substring(0,$source.IndexOf('$taskProfile ='))
$mock=$mock.Replace('New-Object -ComObject PowerPoint.Application','$testApplication')
$mock=$mock.Replace('[void][Runtime.InteropServices.Marshal]::ReleaseComObject($taskDeck)','$testState.releasedDeck=$true').Replace('[void][Runtime.InteropServices.Marshal]::ReleaseComObject($taskApp)','$testState.releasedApp=$true')
if ($mock -match 'ComObject|\.Quit\(') { throw 'COM calls not isolated' }
$run=[scriptblock]::Create($mock)
foreach ($failure in @($false,$true)) {
    $testState=@{closed=0;count=0}
    $folder=Join-Path ([IO.Path]::GetTempPath()) ('slides check '+[guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $folder)
    $slide=[pscustomobject]@{}
    Add-Member -InputObject $slide -MemberType ScriptMethod -Name Export -Value {
        param($path,$kind,$w,$h)
        if ($failure) { throw 'synthetic export error' }
        if ($kind -ne 'PNG' -or $w -ne 1440 -or $h -ne 1080) { throw '4:3 size mismatch' }
        $testState.count++
    }
    $slides=[pscustomobject]@{Count=2}
    Add-Member -InputObject $slides -MemberType ScriptMethod -Name Item -Value { return $slide }
    $deck=[pscustomobject]@{Slides=$slides;PageSetup=@{SlideWidth=720;SlideHeight=540}}
    Add-Member -InputObject $deck -MemberType ScriptMethod -Name Close -Value { $testState.closed++ }
    $docs=[pscustomobject]@{}
    Add-Member -InputObject $docs -MemberType ScriptMethod -Name Open -Value {
        param($f,$readOnly,$untitled,$show)
        if (!$readOnly -or $show) { throw 'source must be read-only and hidden' }
        return $deck
    }
    $testApplication=[pscustomobject]@{Presentations=$docs}
    try { & $run -Course $folder; if ($failure) { throw 'missed exception' } }
    catch { if (!$failure -or $_.Exception.Message -notmatch 'synthetic export error') { throw } }
    if ($testState.closed -ne 1 -or !$testState.releasedDeck -or !$testState.releasedApp -or (!$failure -and $testState.count -ne 2)) { throw 'cleanup or page count failed' }
    [IO.Directory]::Delete((Join-Path $folder 'slides'))
    [IO.Directory]::Delete($folder)
    Write-Output "Office mock failure=$failure PASS"
}
