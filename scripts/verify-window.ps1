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
 [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr h);
}
"@
$exe=(Resolve-Path target/package/D03-standard/wox-rust.exe).Path
if(![M0Window]::RegisterHotKey(0,42,3,32)){throw 'Shortcut unavailable'}
try{
 $p=Start-Process $exe -WindowStyle Hidden -ArgumentList '--smoke' -PassThru -Wait
 if($p.ExitCode -ne 2){throw "Expected conflict, got $($p.ExitCode)"}
 'Conflict detected'
} finally {[void][M0Window]::UnregisterHotKey(0,42)}
$first=Start-Process $exe -WindowStyle Hidden -PassThru
Start-Sleep -Milliseconds 700
$h=[M0Window]::FindWindow('WoxRustM0',0)
[uint32]$owner=0
[void][M0Window]::GetWindowThreadProcessId($h,[ref]$owner)
if($owner -ne $first.Id){throw 'Window mismatch'}
try{
 $second=Start-Process $exe -WindowStyle Hidden -PassThru
 if(!$second.WaitForExit(3000) -or $second.ExitCode -ne 3){throw 'Single-instance check failed'}
 'Single instance OK'
 foreach($expected in $true,$false){
  [void][M0Window]::PostMessageW($h,0x312,1,0)
  Start-Sleep -Milliseconds 250
  if([M0Window]::IsWindowVisible($h) -ne $expected){throw 'Toggle failed'}
 }
 'Toggle OK'
} finally {
 [void][M0Window]::PostMessageW($h,16,0,0)
 if(!$first.WaitForExit(3000)){throw 'Exit timeout'}
}
