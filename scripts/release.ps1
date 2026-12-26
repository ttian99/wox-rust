$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$metadata=cargo metadata --offline --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
if($LASTEXITCODE){throw 'Cargo metadata failed'}
$version=($metadata.packages|Where-Object name -eq 'wox-rust').version
$name="WoxRust-$version-windows-x64"
$dir="target/package/$name"
New-Item -ItemType Directory -Force $dir | Out-Null
if(!$env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR="target"}
cargo build --offline --release --locked
if($LASTEXITCODE){throw 'Build failed'}
$dll='target/sdk/dll/Everything64.dll'
if((Get-FileHash $dll).Hash -ne '81B5BE18126ACD2C2B913F8F4A821E476B18393CDD3DEBD03387C50AFD8DB88F'){throw 'SDK changed: check binary and license before packaging'}
Copy-Item "$env:CARGO_TARGET_DIR/release/wox-rust.exe",$dll,docs/README.txt $dir -Force
Copy-Item LICENSE "$dir/LICENSE.txt" -Force
$notices=@(
 'Wox Rust | third-party notices'
 'Everything SDK (voidtools) https://www.voidtools.com/support/everything/sdk/'
 ((Get-Content target/sdk/src/Everything.c -First 24) -join "`n")
 'Rust standard library (MIT) https://github.com/rust-lang/rust'
 (Get-Content "$(rustc --print sysroot)/share/doc/rust/licenses/MIT.txt" -Raw).Replace('<year> <copyright holders>','The Rust Project Developers')
 'SQLite (public domain) https://www.sqlite.org/copyright.html'
 'pinyin-data 0.13.0 (MIT) https://github.com/mozillazg/pinyin-data'
 (Get-Content vendor/pinyin-0.10.0/LICENSE -Raw)
 foreach($pkg in $metadata.packages){
  if($pkg.name -eq 'wox-rust'){continue}
  "$($pkg.name) $($pkg.version) · $($pkg.license)"
  $licenses=@(Get-ChildItem -File -LiteralPath (Split-Path $pkg.manifest_path) | Where-Object Name -match '^LICENSE(-MIT|-UNICODE|-BOOST)?$')
  if(!$licenses){throw "Missing notice: $($pkg.name)"}
  foreach($file in $licenses){Get-Content $file.FullName -Raw}
 }
)
($notices -join "`n`n")|Set-Content "$dir/THIRD-PARTY.txt" -Encoding utf8
$items=@(Get-ChildItem $dir -File)
if(($items|Measure-Object Length -Sum).Sum -gt 5000000){throw 'Unpacked payload exceeds 5 MB'}
if($items.Count -ne 5){throw 'Unexpected artifacts in release directory'}
$items | Select-Object Name,Length,@{n='SHA256';e={(Get-FileHash $_.FullName).Hash}}|Export-Csv "$dir.csv"
Compress-Archive -LiteralPath $items.FullName -DestinationPath "$dir.zip" -Force
if((Get-Item "$dir.zip").Length -gt 3000000){throw 'ZIP exceeds 3 MB'}
$hash=(Get-FileHash "$dir.zip").Hash
"$hash  $name.zip"|Set-Content "$dir.zip.sha256" -Encoding ascii
"Total=$((($items|Measure-Object Length -Sum).Sum)) Zip=$((Get-Item "$dir.zip").Length) SHA256=$hash"
if((Get-Item "$dir/wox-rust.exe").VersionInfo.ProductVersion -ne $version){throw 'Version mismatch'}
& "$PSScriptRoot/installer.ps1" -Directory $dir
foreach($extension in 'zip','msi'){
 if((Get-Item "$dir.$extension").Length -gt 5000000){throw "Package exceeds budget: $extension"}
}
