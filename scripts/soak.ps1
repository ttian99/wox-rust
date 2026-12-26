param([ValidateRange(10,86400)][int]$Seconds=28800,[string]$Version='1.5.1',[switch]$EnforceIdle,[switch]$ProbeInput,[string]$Directory)
$ErrorActionPreference='Stop'
if(!$Directory){$Directory="$PSScriptRoot/../target/package/WoxRust-$Version-windows-x64"}
$exe=(Resolve-Path "$Directory/wox-rust.exe").Path
if($ProbeInput -and $EnforceIdle){throw 'Input diagnostics and idle measurement must run separately'}
$root=New-Item -ItemType Directory "$PSScriptRoot/../target/m3-test-$([guid]::NewGuid())"
$profileDir=New-Item -ItemType Directory "$root/WoxRust"
'{"version":1,"hotkey":"Ctrl+Alt+Shift+J","show_on_start":false}' | Set-Content "$profileDir/settings.json"
Add-Type -Name Soak -Namespace WoxCheck -MemberDefinition @"
[System.Runtime.InteropServices.DllImport("user32",CharSet=System.Runtime.InteropServices.CharSet.Unicode)]public static extern System.IntPtr FindWindow(string c,string t);
[System.Runtime.InteropServices.DllImport("user32")]public static extern bool IsWindowVisible(System.IntPtr h);
[System.Runtime.InteropServices.DllImport("user32")]public static extern uint GetWindowThreadProcessId(System.IntPtr h,out uint pid);
[System.Runtime.InteropServices.DllImport("user32")]public static extern bool PostMessageW(System.IntPtr h,uint m,int a,int b);
[System.Runtime.InteropServices.DllImport("user32")]public static extern uint GetGuiResources(System.IntPtr proc,uint kind);
"@
$out="$root/soak.csv"
"Samples in $out"
$previous=$env:LOCALAPPDATA
try {
    $env:LOCALAPPDATA=$root.FullName
    $p=Start-Process $exe -WindowStyle Hidden -PassThru -ArgumentList '--verify-window'
} finally { $env:LOCALAPPDATA=$previous }
try {
    Start-Sleep -Seconds 4
    if($ProbeInput){
        $h=[WoxCheck.Soak]::FindWindow('WoxRustVerify','Wox Rust')
        [uint32]$owner=0
        [void][WoxCheck.Soak]::GetWindowThreadProcessId($h,[ref]$owner)
        if($owner -ne $p.Id){throw 'Unexpected window owner'}
        $base=@()
        foreach($phase in 'before','show','hide','settled'){
            if($phase -in 'show','hide'){
                [void][WoxCheck.Soak]::PostMessageW($h,0x312,1,0)
                Start-Sleep -Milliseconds 1200
            }
            if([WoxCheck.Soak]::IsWindowVisible($h) -ne ($phase -eq 'show')){throw "Unexpected visibility: $phase"}
            if($phase -eq 'settled'){Start-Sleep -Seconds $Seconds}
            $p.Refresh()
            if($p.HasExited){throw 'Unexpected exit'}
            $modules=@($p.Modules | Where-Object {$_.FileName -notlike "$env:SystemRoot\*"} | ForEach-Object {$_.ModuleName})
            if($phase -eq 'before'){$base=$modules;$lastPrivate=$p.PrivateMemorySize64}
            $row=[pscustomobject]@{Phase=$phase;Private=$p.PrivateMemorySize64;Delta=$p.PrivateMemorySize64-$lastPrivate;Threads=$p.Threads.Count;Handles=$p.HandleCount;GDI=[WoxCheck.Soak]::GetGuiResources($p.Handle,0);USER=[WoxCheck.Soak]::GetGuiResources($p.Handle,1);Added=(@($modules|Where-Object {$_ -notin $base}) -join ',')}
            $lastPrivate=$row.Private
            $row | Export-Csv $out -Append
            $row | Format-List
        }
        return
    }
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $interval=if($Seconds -lt 1800){1}else{60}
    $startCpu=$p.TotalProcessorTime.TotalSeconds
    $lastSample=0.0
    $maxGap=0.0
    while($true){
        $p.Refresh()
        if($p.HasExited){throw 'Isolated process exited'}
        $elapsed=$timer.Elapsed.TotalSeconds
        $maxGap=[Math]::Max($maxGap,($elapsed-$lastSample))
        $lastSample=$elapsed
        [pscustomobject]@{
            Seconds=[Math]::Round($elapsed,3)
            Private=$p.PrivateMemorySize64
            Threads=$p.Threads.Count
            Handles=$p.HandleCount
            GDI=[WoxCheck.Soak]::GetGuiResources($p.Handle,0)
            USER=[WoxCheck.Soak]::GetGuiResources($p.Handle,1)
            CPU=$p.TotalProcessorTime.TotalSeconds-$startCpu
        } | Export-Csv $out -Append
        if($elapsed -ge $Seconds){break}
        Start-Sleep -Seconds ([Math]::Min([double]$interval,$Seconds-$elapsed))
    }
    $data=@(Import-Csv $out)
    $cpuSeconds=$p.TotalProcessorTime.TotalSeconds-$startCpu
    $cpuPercent=100*$cpuSeconds/$elapsed
    $private=@($data | ForEach-Object {[long]$_.Private} | Sort-Object)
    $median=($private[[int][math]::Floor(($private.Count-1)/2)]+$private[[int][math]::Floor($private.Count/2)])/2
    "CPU seconds=$cpuSeconds one-core percent=$([math]::Round($cpuPercent,4)) private median=$median max gap=$([math]::Round($maxGap,2))s"
    if($EnforceIdle -and ($Seconds -lt 180 -or $cpuPercent -gt 0.1 -or $median -gt 20000000)){throw 'Idle test needs >=180 s, <=0.1% of one core and <=20 MB median private bytes'}
    if($maxGap -gt 2*$interval+2 -or $data.Count -lt 0.95*$Seconds/$interval){throw 'Sampling gaps, repeat with sleep disabled'}
    if($Seconds -ge 180){
        foreach($key in 'Private','Handles','GDI','USER','Threads'){
            $growth=($data[-10..-1]|Measure-Object $key -Average).Average - ($data[5..14]|Measure-Object $key -Average).Average
            "$key growth=$growth"
            $limit=if($key -eq 'Private'){4MB}else{16}
            if($growth -gt $limit){throw "Resource growth $key"}
        }
    }
    "Measured $Seconds seconds, $($data.Count) samples"
} finally {
    if(!$p.HasExited){
        $h=[WoxCheck.Soak]::FindWindow('WoxRustVerify','Wox Rust')
        [uint32]$owner=0
        [void][WoxCheck.Soak]::GetWindowThreadProcessId($h,[ref]$owner)
        if($owner -ne $p.Id){throw 'Unexpected window owner'}
        [void][WoxCheck.Soak]::PostMessageW($h,16,0,0)
        if(!$p.WaitForExit(5000)){throw 'Exit timeout'}
    }
}
