param([switch]$Python, [switch]$Count)
if ($Count -and $Python) { throw "Select one example" }
$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot/../.."
try {
    $name = if ($Python) { 'pyecho' } elseif ($Count) { 'count' } else { 'echo' }
    $out = (New-Item -ItemType Directory -Force "target/plugin-examples/$name").FullName
    $manifest = "$PSScriptRoot/$name.json"
    $version = (Get-Content -Raw $manifest | ConvertFrom-Json).version
    if ($Python) {
        python -m PyInstaller --onefile --name pyecho --distpath $out --workpath "$out/work" --specpath $out "$PSScriptRoot/echo.py"
        if ($LASTEXITCODE) { throw 'PyInstaller failed' }
    } else {
        cargo build --locked --release --example $name
        if ($LASTEXITCODE) { throw 'Cargo failed' }
        $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
        Copy-Item "$target/release/examples/$name.exe" $out -Force
    }
    Copy-Item $manifest "$out/plugin.json" -Force
    $zip = "$out/$name-$version.zip"
    Compress-Archive -LiteralPath "$out/plugin.json","$out/$name.exe" -DestinationPath $zip -Force
    Get-FileHash $zip
} finally {
    Pop-Location
}
