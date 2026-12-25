param([Parameter(Mandatory)][long]$ReleaseId)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$version=(cargo metadata --locked --offline --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
$base="target/package/WoxRust-$version-windows-x64"
$commit=git rev-parse HEAD
if((git rev-parse "v$version^{commit}") -ne $commit -or (Get-Content target/package/commit.txt -Raw).Trim() -ne $commit){throw 'Tag or artifact commit mismatch'}
if(git status --porcelain){throw 'Dirty checkout'}
& ./scripts/check-release-ci.ps1 -Commit $commit -Tag "v$version" -IncludeTag
$headers=@{Accept='application/vnd.github+json'}
if($env:GH_TOKEN){$headers.Authorization="Bearer $env:GH_TOKEN"}
$r=Invoke-RestMethod "https://api.github.com/repos/ttian99/wox-rust/releases/$ReleaseId" -Headers $headers
if($r.tag_name -cne "v$version" -or $r.assets.Count -ne 9){throw 'Unexpected release'}
$files=@('zip','msi','zip.sha256','msi.sha256','zip.sig','msi.sig')|ForEach-Object {Get-Item "$base.$_"}
foreach($plugin in 'echo','count','pyecho'){$files+=Get-Item "target/plugin-examples/$plugin/$plugin-1.0.0.zip"}
foreach($f in $files){
    $asset=@($r.assets|Where-Object name -ceq $f.Name)
    if($asset.Count -ne 1 -or $asset[0].state -ne 'uploaded' -or $asset[0].size -ne $f.Length -or
       $asset[0].digest -ne "sha256:$((Get-FileHash $f.FullName).Hash)"){throw "Mismatch $($f.Name)"}
}
$env:WOX_VERSION=$version
$env:WOX_MODE='verify'
$env:WOX_STAGE=(Resolve-Path target/package).Path
$env:WOX_MODULUS=(Get-Content src/update-key.txt -Raw).Trim()
foreach($ext in 'zip','msi'){
    $file=Get-Item "$base.$ext"
    $env:WOX_PACKAGE=$file.Name
    $env:WOX_SIZE=$file.Length
    & powershell.exe -NoProfile -NonInteractive -Command (Get-Content src/update.ps1 -Raw)
    if($LASTEXITCODE){throw "Signature failure $ext"}
}
'Verified CI, commit, nine assets and both update signatures'
