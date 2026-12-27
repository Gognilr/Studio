# Native, read-only playback; early exit never yields a completion.
$ErrorActionPreference="Stop"
Add-Type -AssemblyName PresentationFramework
$w=New-Object Windows.Window
$w.Title="完整播放本次成片（提前关闭不计入复核）"
$w.Width=900; $w.Height=580
$w.MaxWidth=[Windows.SystemParameters]::WorkArea.Width
$w.MaxHeight=[Windows.SystemParameters]::WorkArea.Height
$w.WindowStartupLocation="CenterScreen"
$m=New-Object Windows.Controls.MediaElement
$m.LoadedBehavior="Manual"; $m.UnloadedBehavior="Stop"
$m.ScrubbingEnabled=$false; $m.Volume=1; $m.SpeedRatio=1
$w.Content=$m
$script:rc=2; $script:length=0; $script:last=0; $script:lastWall=0
$t=New-Object Windows.Threading.DispatcherTimer
$t.Interval=[TimeSpan]::FromMilliseconds(250)
$clock=[Diagnostics.Stopwatch]::new()
$owner=[Diagnostics.Process]::GetProcessById([int]$env:STUDIO_REVIEW_OWNER)
$guard=New-Object Windows.Threading.DispatcherTimer
$guard.Interval=[TimeSpan]::FromSeconds(1)
$guard.add_Tick({if($owner.HasExited){$script:rc=2;$w.Close()}})
$guard.Start()
$m.add_MediaOpened({
  if(!$m.NaturalDuration.HasTimeSpan -or !$m.HasAudio -or !$m.HasVideo){$script:rc=3;$w.Close();return}
  $script:length=$m.NaturalDuration.TimeSpan.TotalMilliseconds
  $clock.Restart(); $t.Start()
})
$t.add_Tick({
  $pos=$m.Position.TotalMilliseconds; $now=$clock.Elapsed.TotalMilliseconds
  if($pos+300 -lt $script:last -or ($pos-$script:last) -gt ($now-$script:lastWall+600)){$script:rc=3;$w.Close();return}
  $script:last=$pos; $script:lastWall=$now
})
$m.add_MediaFailed({$script:rc=3;$w.Close()})
$m.add_MediaEnded({
  if($script:length -gt 0 -and $clock.Elapsed.TotalMilliseconds+300 -ge $script:length -and
    $m.Position.TotalMilliseconds+300 -ge $script:length -and $m.Position.TotalMilliseconds-$script:last -le $clock.Elapsed.TotalMilliseconds-$script:lastWall+600){$script:rc=0}else{$script:rc=3}
  $w.Close()
})
# Do not count time when the native review window is minimized or behind another window.
$w.add_Deactivated({if($clock.IsRunning){$clock.Stop();$m.Pause();$t.Stop()}})
$w.add_Activated({if($script:length -gt 0 -and !$clock.IsRunning){$clock.Start();$m.Play();$t.Start()}})
$w.add_Loaded({$m.Source=[Uri]::new($env:STUDIO_REVIEW_COURSE);$m.Play()})
try {[void]$w.ShowDialog()}finally{$guard.Stop();$owner.Dispose();$t.Stop();$clock.Stop();$m.Close()}
exit $script:rc
