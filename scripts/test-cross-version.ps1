# Run in a separate pwsh process with local signed release artifacts.
param([string]$Previous='1.4.0',[string]$Current='1.5.0')
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$old="target/package/WoxRust-$Previous-windows-x64"
$new="target/package/WoxRust-$Current-windows-x64"
if([version]$Previous -ge [version]$Current -or (Get-FileHash "$old.zip").Hash -ne ((Get-Content "$old.zip.sha256") -split ' ')[0]){throw 'Invalid baseline'}
$root=(New-Item -Type Directory "target/m3-test-cross-$([guid]::NewGuid())").FullName
$env:LOCALAPPDATA=$root
$env:WOX_STAGE=(New-Item -Type Directory "$root/stage").FullName
$env:WOX_EXE="$root/program/wox-rust.exe"
$env:WOX_PARENT='2147483647'
Expand-Archive "$old.zip" "$root/program"
New-Item -Type Directory "$root/WoxRust" | Out-Null
$config="$root/WoxRust/settings.json"
[IO.File]::WriteAllText($config,'{"version":1,"hotkey":"Ctrl+Alt+Shift+J","rows":7,"clips":false}')
function Test-Window($version){
    if((Get-Item $env:WOX_EXE).VersionInfo.ProductVersion -ne $version){throw 'Wrong version'}
    $p=Start-Process $env:WOX_EXE -ArgumentList '--verify-window','--smoke' -WindowStyle Hidden -PassThru -Wait
    if($p.ExitCode){throw "Window $version failed $($p.ExitCode)"}
}
Test-Window $Previous
$hash=(Get-FileHash $config).Hash
$env:WOX_MODULUS=(Get-Content src/update-key.txt -Raw).Trim()
$env:WOX_VERSION=$Current
$code=Get-Content src/update.ps1 -Raw
$code=$code -replace '(?m)^ +Receive-Update "https://github.com/.*$', '$bytes=[IO.File]::ReadAllBytes($env:WOX_FIXTURE+$suffix); $file.Write($bytes,0,$bytes.Length)'
$code=$code -replace '(?m)^ +.*MessageBox\]::Show.*$', 'throw "Apply failed"'
$code=$code.Replace('Start-Process -FilePath $exe -WorkingDirectory $dir -PassThru','Start-Process -FilePath $env:WOX_EXE -ArgumentList "--verify-window","--smoke" -WindowStyle Hidden -PassThru -Wait')
$code=$code.Replace('Start-Process -FilePath $exe -WorkingDirectory $dir','$null=0')
if($code.Contains('Receive-Update "https://') -or $code.Contains('Start-Process -FilePath $exe')){throw 'Unexpected helper'}
foreach($ext in 'msi','zip'){
    $source=Get-Item "$new.$ext"
    $env:WOX_FIXTURE=$source.FullName
    $env:WOX_PACKAGE=$source.Name
    $env:WOX_SIZE=$source.Length
    $env:WOX_MODE='fetch'
    & powershell.exe -NoProfile -NonInteractive -Command $code
    if($LASTEXITCODE){throw "$ext signature failed $LASTEXITCODE"}
}
$env:WOX_MODE='apply'
& powershell.exe -NoProfile -NonInteractive -Command $code
if($LASTEXITCODE -or (Test-Path "$root/stage/failed.txt")){throw 'Apply failed'}
foreach($entry in Import-Csv "$old.csv"){
    if((Get-FileHash "$root/stage/backup/$($entry.Name)").Hash -ne $entry.SHA256){throw 'Backup mismatch'}
}
foreach($entry in Import-Csv "$new.csv"){
    if((Get-FileHash "$root/program/$($entry.Name)").Hash -ne $entry.SHA256){throw 'Payload mismatch'}
}
Test-Window $Current
if((Get-FileHash $config).Hash -ne $hash){throw 'Settings changed'}
"Cross-version OK $Previous -> $Current"
