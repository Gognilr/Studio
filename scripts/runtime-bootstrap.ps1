# Cold bootstrap for machines without system Python. Never execute candidate code
# until the complete runtime/skill directories match the release-owned records.
function Resolve-VerifiedPython([string]$InstallRoot) {
  $root = [IO.Path]::GetFullPath($InstallRoot)
  $engine = Join-Path $root 'engines/TrainingVoiceOffline'
  $manifestDir = Join-Path $root 'resources/runtime-manifest'
  $pins = @{
    'windows-cpu.json'='d516b2a6e2351c84a83f4927088185a6b82266bbff090da177dead1250b42b09'
    'skills.json'='663ec18a90a4993734bd94e45ed84ed4b822ba4f932c724159f381d7e812d758'
  }
  function Assert-Plain([string]$p) {
    $info = Get-Item -LiteralPath $p -Force -ErrorAction Stop
    if (($info.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw "Reparse point: $($info.Name)" }
  }
  foreach ($dir in @($engine,$manifestDir)) {
    for ($p=$dir;$p;$p=[IO.Path]::GetDirectoryName($p)) { Assert-Plain $p }
  }
  $rows=[Collections.Generic.Dictionary[string,object]]::new([StringComparer]::OrdinalIgnoreCase)
  foreach($name in $pins.Keys) {
    $p=Join-Path $manifestDir $name;Assert-Plain $p
    if((Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash -ne $pins[$name]) {throw "Untrusted manifest: $name"}
    $m=Get-Content -LiteralPath $p -Raw -Encoding utf8|ConvertFrom-Json
    foreach($r in $m.files){$rows.Add($r.file,$r)}
  }
  $pending=[Collections.Generic.Stack[string]]::new();$pending.Push($engine)
  while($pending.Count) {
    $dir=$pending.Pop()
    foreach($item in Get-ChildItem -LiteralPath $dir -Force -ErrorAction Stop){
      Assert-Plain $item.FullName
      if($item.PSIsContainer){$pending.Push($item.FullName);continue}
      $rel=[IO.Path]::GetRelativePath($engine,$item.FullName).Replace('\','/')
      if(-not $rows.ContainsKey($rel)){throw "Unlisted file: $rel"}
      $entry=$rows[$rel]
      if($rel -cne $entry.file -or $item.Length -ne $entry.bytes -or (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash -ne $entry.sha256){throw "Changed file: $rel"}
      [void]$rows.Remove($rel)
    }
  }
  if($rows.Count){throw "Missing listed files: $($rows.Count)"}
  return Join-Path $engine 'runtime/python/python.exe'
}
