$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$root=(New-Item -ItemType Directory "target/launch-$([guid]::NewGuid())").FullName
$ws=New-Object -ComObject WScript.Shell
$token=[guid]::NewGuid().ToString()
foreach($i in 1,2){
 $dir=New-Item -ItemType Directory -Force "$root/working$i"
 $link=$ws.CreateShortcut("$root/fixture$i.lnk")
 $link.TargetPath="$env:SystemRoot\System32\cmd.exe"
 $link.Arguments="/d /c echo $token-$i >result.txt"
 $link.WorkingDirectory=$dir.FullName
 $link.WindowStyle=7
 $link.Save()
}
$env:WOX_FIXTURES=$root
try{cargo test --locked --offline panel::launch_fixtures -- --ignored --exact}finally{Remove-Item Env:WOX_FIXTURES}
if($LASTEXITCODE){throw 'Launch test failed'}
Start-Sleep -Seconds 1
foreach($i in 1,2){
 if((Get-Content "$root/working$i/result.txt" -Raw).Trim() -ne "$token-$i"){throw "Wrong shortcut $i"}
}
'Shortcut arguments and working directories OK'
