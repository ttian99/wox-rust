param([ValidateRange(10,86400)][int]$Seconds=28800,[string]$Version='1.3.0')
$ErrorActionPreference='Stop'
$exe=(Resolve-Path "$PSScriptRoot/../target/package/WoxRust-$Version-windows-x64/wox-rust.exe").Path
$root=New-Item -ItemType Directory "$PSScriptRoot/../target/m3-test-$([guid]::NewGuid())"
$profileDir=New-Item -ItemType Directory "$root/WoxRust"
'{"version":1,"hotkey":"Ctrl+Alt+Shift+J","show_on_start":false}' | Set-Content "$profileDir/settings.json"
Add-Type -Name Soak -Namespace WoxCheck -MemberDefinition @"
[System.Runtime.InteropServices.DllImport("user32",CharSet=System.Runtime.InteropServices.CharSet.Unicode)]public static extern System.IntPtr FindWindow(string c,string t);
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
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $interval=if($Seconds -lt 600){1}else{60}
    while($true){
        $p.Refresh()
        if($p.HasExited){throw 'Isolated process exited'}
        $elapsed=$timer.Elapsed.TotalSeconds
        [pscustomobject]@{
            Seconds=[int]$elapsed
            Private=$p.PrivateMemorySize64
            Handles=$p.HandleCount
            GDI=[WoxCheck.Soak]::GetGuiResources($p.Handle,0)
            USER=[WoxCheck.Soak]::GetGuiResources($p.Handle,1)
            CPU=$p.CPU
        } | Export-Csv $out -Append
        if($elapsed -ge $Seconds){break}
        Start-Sleep -Seconds ([Math]::Min([double]$interval,$Seconds-$elapsed))
    }
    $data=@(Import-Csv $out)
    if($data.Count -lt 0.95*$Seconds/$interval){throw 'Sampling gaps, repeat with sleep disabled'}
    if($Seconds -ge 3600){
        foreach($key in 'Private','Handles','GDI','USER'){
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
