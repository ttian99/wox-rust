param([string]$Directory="target/package/WoxRust-1.8.0-windows-x64",[switch]$NoSdk)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class M0Window {
 [DllImport("user32")] public static extern bool RegisterHotKey(IntPtr h,int id,uint mods,uint key);
 [DllImport("user32")] public static extern bool UnregisterHotKey(IntPtr h,int id);
 [DllImport("user32",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c,IntPtr title);
 [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32")] public static extern bool PostMessageW(IntPtr h,uint m,IntPtr a,IntPtr b);
 [DllImport("user32")] public static extern IntPtr GetDlgItem(IntPtr h,int id);
 [DllImport("user32",CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h,uint msg,IntPtr a,string b);
 [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr h);
 [DllImport("user32")] public static extern bool GetWindowRect(IntPtr h,[Out] int[] rc);
 [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr h);
}
"@
$testHome=(New-Item -ItemType Directory -Path ("target/m3-test-"+[guid]::NewGuid())).FullName
$previousHome=$env:LOCALAPPDATA
try {
$env:LOCALAPPDATA=$testHome
$exe=(Resolve-Path "$Directory/wox-rust.exe").Path
if($NoSdk){
    # Never rely on the caller to remove a DLL from an existing build.
    $copy=New-Item -ItemType Directory "$testHome/no-sdk"
    Copy-Item -LiteralPath $exe -Destination $copy.FullName
    $exe=Join-Path $copy.FullName 'wox-rust.exe'
}
$profileDir=New-Item -ItemType Directory "$testHome/WoxRust"
'{"version":1,"hotkey":"Ctrl+Alt+Shift+J"}' | Set-Content "$profileDir/settings.json"
if(![M0Window]::RegisterHotKey(0,42,7,74)){throw 'Shortcut unavailable'}
try{
 $p=Start-Process $exe -WindowStyle Hidden -ArgumentList '--verify-window','--smoke' -PassThru -Wait
 if($p.ExitCode -ne 2){throw "Expected conflict, got $($p.ExitCode)"}
 'Conflict detected'
} finally {[void][M0Window]::UnregisterHotKey(0,42)}
# Smoke above checks blur hiding. Keep the toggle assertions independent
# of unrelated focus changes on the shared desktop.
'{"version":1,"hotkey":"Ctrl+Alt+Shift+J","hide_on_blur":false}' | Set-Content "$profileDir/settings.json"
$first=Start-Process $exe -WindowStyle Hidden -PassThru -ArgumentList '--verify-window'
Start-Sleep -Milliseconds 700
$h=[M0Window]::FindWindow('WoxRustVerify',0)
[uint32]$owner=0
[void][M0Window]::GetWindowThreadProcessId($h,[ref]$owner)
if($owner -ne $first.Id){throw 'Window mismatch'}
try{
 $second=Start-Process $exe -WindowStyle Hidden -PassThru -ArgumentList '--verify-window'
 if(!$second.WaitForExit(3000) -or $second.ExitCode -ne 3){throw 'Single-instance check failed'}
 'Single instance OK'
 foreach($event in @(@(0x2b1,7),@(0x2b1,8),@(0x218,18))){
    [void][M0Window]::SendMessage($h,$event[0],$event[1],$null)
 }
 if([M0Window]::RegisterHotKey(0,42,7,74)){
    [void][M0Window]::UnregisterHotKey(0,42)
    throw 'Shortcut lost after resume'
 }
 'Session lock/unlock and resume messages OK'
 # Startup now opens the launcher. Normalize its state before testing the hotkey.
 if([M0Window]::IsWindowVisible($h)){
  [void][M0Window]::SendMessage($h,0x312,1,$null)
  Start-Sleep -Milliseconds 250
  if([M0Window]::IsWindowVisible($h)){throw 'Startup toggle failed'}
 }
 foreach($expected in $true,$false){
  [void][M0Window]::SendMessage($h,0x312,1,$null)
  Start-Sleep -Milliseconds 250
  if($expected){
    Start-Sleep -Milliseconds 1600
    $edit=[M0Window]::GetDlgItem($h,100)
    $rc=New-Object int[] 4
    [void][M0Window]::GetWindowRect($h,$rc)
    $before=$rc[3]-$rc[1]
    foreach($code in 0x3a,0xff1a){
      [void][M0Window]::SendMessage($edit,12,0,"")
      [void][M0Window]::PostMessageW($edit,0x102,$code,0)
      Start-Sleep -Milliseconds 250
      if($first.HasExited){throw "Colon input crashed"}
      [void][M0Window]::GetWindowRect($h,$rc)
      $height=$rc[3]-$rc[1]
      if($code -eq 0x3a){$menuHeight=$height}
      if($height -le $before -or $height -ne $menuHeight){throw "Colon menu mismatch"}
    }
    foreach($q in "：set 蓝牙","：ｔｅｘｔ　b64　你好：📁","：ｃａｌｃ　1+2",":file ：","报告：测试","：sys",":file ：","："){
      [void][M0Window]::SendMessage($edit,12,0,$q)
      Start-Sleep -Milliseconds 300
      if($first.HasExited -or $first.Responding -eq $false){throw "Unresponsive after $q"}
    }
    "Full-width colon + file-result rendering OK"
    $clock=[Diagnostics.Stopwatch]::StartNew()
    [void][M0Window]::SendMessage($edit,12,0,"a")
    [void][M0Window]::SendMessage($h,15,0,$null)
    $clock.Stop()
    [void][M0Window]::GetWindowRect($h,$rc)
    if($rc[3]-$rc[1] -le $before){throw "No results"}
    "Query and paint ms=$($clock.Elapsed.TotalMilliseconds)"
    $times=foreach($i in 1..100){
      $query=@("a","co","c","e")[$i%4]
      $clock.Restart()
      [void][M0Window]::SendMessage($edit,12,0,$query)
      [void][M0Window]::SendMessage($h,15,0,$null)
      $clock.Stop()
      $clock.Elapsed.TotalMilliseconds
    }
    $sorted=$times|Sort-Object
    "Warm query + paint (100) median=$($sorted[49]) ms p95=$($sorted[94]) ms max=$($sorted[99]) ms"
    foreach($key in 40,34,33,38,116){[void][M0Window]::PostMessageW($edit,256,$key,0)}
    foreach($q in "co","code","中文","a"){[void][M0Window]::SendMessage($edit,12,0,$q)}
    Start-Sleep -Milliseconds 1400
    if(!$NoSdk){
    # A single status row also expands the window while Everything is busy.
    # Wait for multiple results before sending the one right-click.
    [void][M0Window]::SendMessage($edit,12,0,"ext:pdf")
    $threshold=$before+80*[M0Window]::GetDpiForWindow($h)/96
    $clock.Restart()
    do {
      Start-Sleep -Milliseconds 25
      [void][M0Window]::GetWindowRect($h,$rc)
    } while($rc[3]-$rc[1] -lt $threshold -and $clock.ElapsedMilliseconds -lt 1600)
    if($rc[3]-$rc[1] -lt $threshold){throw "Missing Everything rows after $($clock.ElapsedMilliseconds) ms"}
    [void][M0Window]::PostMessageW($h,517,0,(([int](85*[M0Window]::GetDpiForWindow($h)/96)) * 65536 + 30))
    Start-Sleep -Milliseconds 250
    if([M0Window]::SendMessage($edit,14,0,$null).ToInt32() -ne 0){throw "Menu failed"}
    [void][M0Window]::PostMessageW($edit,256,27,0)
    Start-Sleep -Milliseconds 250
    if([M0Window]::SendMessage($edit,14,0,$null).ToInt32() -ne 7){throw "Restore failed"}
    "Everything + menu + Esc OK"
    } else {
      # A single local fixture must expand to the preview layout without the SDK.
      $fixture=New-Item -Type Directory -Path "$testHome/offline scope"
      'local text' | Set-Content -LiteralPath "$fixture/preview.txt"
      $query=':file in:"'+$fixture.FullName+'" ext:txt'
      [void][M0Window]::SendMessage($edit,12,0,$query)
      Start-Sleep -Milliseconds 600
      [void][M0Window]::GetWindowRect($h,$rc)
      $collapsed=$rc[3]-$rc[1]
      [void][M0Window]::PostMessageW($edit,256,0x72,0)
      Start-Sleep -Milliseconds 300
      [void][M0Window]::GetWindowRect($h,$rc)
      if($rc[3]-$rc[1] -le $collapsed){throw 'Offline preview did not expand'}
      [void][M0Window]::PostMessageW($edit,256,0x72,0)
      Start-Sleep -Milliseconds 200
      [void][M0Window]::GetWindowRect($h,$rc)
      if($rc[3]-$rc[1] -ne $collapsed){throw 'Offline preview did not collapse'}
      'Offline scope + F3 preview OK'
    }
   }
   if([M0Window]::IsWindowVisible($h) -ne $expected){throw "Toggle failed, expected visible=$expected"}
 }
 'Toggle OK'
 [void][M0Window]::PostMessageW($h,0x8003,0,0)
 $deadline=[Diagnostics.Stopwatch]::StartNew()
 do {
    Start-Sleep -Milliseconds 100
    $prefs=[M0Window]::FindWindow('WoxRustVerifyPreferences',0)
    if($deadline.ElapsedMilliseconds -gt 5000){throw 'Preferences timeout'}
 } until ($prefs -and [M0Window]::IsWindowVisible($prefs))
 [void][M0Window]::GetWindowThreadProcessId($prefs,[ref]$owner)
 if($owner -ne $first.Id){throw 'Unexpected preferences owner'}
 $rows=[M0Window]::GetDlgItem($prefs,11)
 [void][M0Window]::SendMessage($rows,12,0,'5')
 [void][M0Window]::PostMessageW($prefs,273,1,0)
 $file=Join-Path $testHome 'WoxRust/settings.json'
 $deadline=[Diagnostics.Stopwatch]::StartNew()
 while((Get-Content $file -Raw | ConvertFrom-Json).rows -ne 5){
    if($deadline.ElapsedMilliseconds -gt 5000){throw 'Save failed'}
    Start-Sleep -Milliseconds 100
 }
 'Preferences save OK'
 if(![M0Window]::IsWindowVisible($h)){[void][M0Window]::PostMessageW($h,0x312,1,0)}
 Start-Sleep -Milliseconds 300
 $proof=Join-Path $testHome 'cmd-test.txt'
 [void][M0Window]::SendMessage($edit,12,0,('> echo WoxTest >"'+$proof+'" & exit'))
 Start-Sleep -Milliseconds 250
 if(Test-Path $proof){throw 'Premature execution'}
 [void][M0Window]::PostMessageW($edit,256,13,0)
 Start-Sleep -Milliseconds 900
 if((Get-Content $proof -Raw).Trim() -ne 'WoxTest'){throw 'Command failed'}
 'CMD preview and Enter OK'
} finally {
 [void][M0Window]::PostMessageW($h,16,0,0)
 if(!$first.WaitForExit(3000)){throw 'Exit timeout'}
}

} finally { $env:LOCALAPPDATA=$previousHome }
