param([string]$Label='M3')
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$out="target/idle-$Label.csv"
$exe=(Resolve-Path "target/package/$Label/wox-rust.exe").Path
$p=Start-Process $exe -WindowStyle Hidden -PassThru
try {
Start-Sleep -Seconds 6
$p.Refresh()
if($p.HasExited){throw "Startup failed"}
$cpu=$p.CPU
$timer=[Diagnostics.Stopwatch]::StartNew()
foreach($i in 0..60){
 if($i){Start-Sleep -Seconds 5}
 $p.Refresh()
 if($p.HasExited){throw "Early exit"}
 $elapsed=$timer.Elapsed.TotalSeconds
 [pscustomobject]@{Seconds=$elapsed;Private=$p.PrivateMemorySize64;Handles=$p.HandleCount;CpuSeconds=($p.CPU-$cpu);EverythingPrivate=((Get-Process Everything -ErrorAction SilentlyContinue|Measure-Object PrivateMemorySize64 -Sum).Sum)} | Export-Csv $out -Append:($i -gt 0)
}
Get-Content $out -Tail 1
}finally{
if(!$p.HasExited){
Add-Type -Name Idle -Namespace Check -MemberDefinition @"
[System.Runtime.InteropServices.DllImport("user32",CharSet=System.Runtime.InteropServices.CharSet.Unicode)]public static extern System.IntPtr FindWindow(string c,string t);
[System.Runtime.InteropServices.DllImport("user32")]public static extern uint GetWindowThreadProcessId(System.IntPtr h,out uint pid);
[System.Runtime.InteropServices.DllImport("user32")]public static extern bool PostMessageW(System.IntPtr h,uint m,int a,int b);
"@
$h=[Check.Idle]::FindWindow("WoxRustM0","Wox Rust")
[uint32]$owner=0
[void][Check.Idle]::GetWindowThreadProcessId($h,[ref]$owner)
if($owner -eq $p.Id){[void][Check.Idle]::PostMessageW($h,16,0,0)}
}
}
