$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$name="WoxRust-0.9.0-windows-x64"
$base="target/package/$name"
$folder=(New-Item -ItemType Directory "target/retest-$([guid]::NewGuid())").FullName
if((Get-FileHash "$base.zip").Hash -ne ((Get-Content "$base.zip.sha256") -split ' ')[0]){throw 'ZIP hash mismatch'}
Expand-Archive "$base.zip" -DestinationPath $folder
foreach($entry in (Import-Csv "$base.csv")){
 if((Get-FileHash (Join-Path $folder $entry.Name)).Hash -ne $entry.SHA256){throw $entry.Name}
}
foreach($iteration in 1,2){
 & pwsh -NoProfile -File scripts/verify-window.ps1 -Directory $folder
 if($LASTEXITCODE){throw 'Desktop regression failed'}
}
$missing=New-Item -ItemType Directory "$folder/no-sdk"
Copy-Item "$folder/wox-rust.exe" $missing.FullName
& pwsh -NoProfile -File scripts/verify-window.ps1 -Directory $missing.FullName -NoSdk
if($LASTEXITCODE){throw 'Offline regression failed'}
'Release checks passed'
