$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$build=cargo test --offline --locked --no-run --message-format=json
if($LASTEXITCODE){throw 'Test build failed'}
$binary=($build|ForEach-Object {ConvertFrom-Json $_}|Where-Object {$_.target.name -eq 'wox-rust' -and $_.executable}).executable
$dir=(New-Item -ItemType Directory "target/offline-$([guid]::NewGuid())").FullName
Copy-Item -LiteralPath $binary -Destination "$dir/test.exe"
$old=$env:WOX_NO_SDK
try{
    $env:WOX_NO_SDK='1'
    & "$dir/test.exe" sdk_recovery --ignored | Out-Host
    if($LASTEXITCODE){throw 'No-SDK check failed'}
    $env:WOX_NO_SDK=$null
    Copy-Item target/sdk/dll/Everything64.dll $dir
    & "$dir/test.exe" sdk_recovery --ignored | Out-Host
    if($LASTEXITCODE){throw 'Offline/timeout recovery failed'}
}finally{$env:WOX_NO_SDK=$old}
