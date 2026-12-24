param([string]$Label='M3',[string]$Features='standard')
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
if ($Label -notmatch '^[a-zA-Z0-9-]+$'){throw 'Invalid label'}
cargo build --release --locked --no-default-features --features "$Features"
if($LASTEXITCODE){throw 'Build failed'}
$dir="target/package/$Label"
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item target/release/wox-rust.exe $dir -Force
if($Features -match 'everything|standard'){Copy-Item target/sdk/dll/Everything64.dll $dir -Force}
$items=Get-ChildItem $dir -File
$items | Select-Object Name,Length | Export-Csv "$dir.csv"
Compress-Archive -Path "$dir/*" -DestinationPath "$dir.zip" -Force
[pscustomobject]@{Label=$Label;Bytes=($items|Measure-Object Length -Sum).Sum;Zip=(Get-Item "$dir.zip").Length}
