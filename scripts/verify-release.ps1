$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$version=(cargo metadata --offline --locked --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
$name="WoxRust-$version-windows-x64"
$base="target/package/$name"
$folder=(New-Item -ItemType Directory "target/retest-$([guid]::NewGuid())").FullName
if((Get-FileHash "$base.zip").Hash -ne ((Get-Content "$base.zip.sha256") -split ' ')[0]){throw 'ZIP hash mismatch'}
Expand-Archive "$base.zip" -DestinationPath $folder
foreach($entry in (Import-Csv "$base.csv")){
 if((Get-FileHash (Join-Path $folder $entry.Name)).Hash -ne $entry.SHA256){throw $entry.Name}
}
if((Get-Item "$folder/wox-rust.exe").VersionInfo.ProductVersion -ne $version){throw 'Version mismatch'}
& "$PSScriptRoot/verify-installer.ps1" -Directory $base
foreach($iteration in 1,2){
 & pwsh -NoProfile -File scripts/verify-window.ps1 -Directory $folder
 if($LASTEXITCODE){throw 'Desktop regression failed'}
}
$missing=New-Item -ItemType Directory "$folder/no-sdk"
Copy-Item "$folder/wox-rust.exe" $missing.FullName
& pwsh -NoProfile -File scripts/verify-window.ps1 -Directory $missing.FullName -NoSdk
if($LASTEXITCODE){throw 'Offline regression failed'}
'Release checks passed'
