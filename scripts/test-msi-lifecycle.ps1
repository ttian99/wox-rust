# No local installs. Only use on a disposable GitHub-hosted Windows runner.
param([switch]$MetadataOnly)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$previous='1.5.1'
$current=(cargo metadata --locked --offline --no-deps --format-version 1|ConvertFrom-Json).packages[0].version
if([version]$current -le [version]$previous){throw 'Select an older baseline'}
$old="WoxRust-$previous-windows-x64.msi"
$baselineDir=if($MetadataOnly){'target/package'}else{$env:RUNNER_TEMP}
$baseline="$baselineDir/$old"
$expected='8C027A86F55747118BD7617DC8D7E395ADDBDD22D41CFC936011DA20A6B5109C'
if(!$MetadataOnly){
    if(!$baselineDir -or $env:GITHUB_ACTIONS -ne 'true' -or $env:WOX_CI_HOST -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows'){throw 'Requires a disposable hosted Windows runner'}
    Invoke-WebRequest "https://github.com/ttian99/wox-rust/releases/download/v$previous/$old" -OutFile $baseline
    "$expected  $old" | Set-Content "$baseline.sha256" -Encoding ascii
}
if((Get-FileHash $baseline).Hash -ne $expected){throw 'Baseline mismatch'}
& ./scripts/verify-upgrade.ps1 -Previous $previous -Current $current -PreviousDirectory $baselineDir
if($MetadataOnly){return}
$profileDir="$env:LOCALAPPDATA\WoxRust"
$dir="$env:LOCALAPPDATA\Programs\WoxRust"
if((Test-Path $dir) -or (Test-Path $profileDir) -or (Test-Path HKCU:\Software\WoxRust)){throw 'Requires a clean profile'}
$exe="$dir\wox-rust.exe"
$new="target/package/WoxRust-$current-windows-x64.msi"
function Invoke-InstallCase($case,$action,$file,$code){
    $path=(Resolve-Path $file).Path
    $log="$env:RUNNER_TEMP\$case.log"
    $p=Start-Process "$env:SystemRoot\System32\msiexec.exe" -WindowStyle Hidden -PassThru -Wait -ArgumentList "$action `"$path`" /qn /norestart /l*v `"$log`""
    if($p.ExitCode -ne $code){throw "$case exit $($p.ExitCode)"}
    if($case -eq 'downgrade' -and !(Select-String -LiteralPath $log -SimpleMatch -Pattern 'A newer version of Wox Rust is already installed.' -Quiet)){throw 'Missing downgrade detection'}
}
Invoke-InstallCase install /i $baseline 0
if((Get-Item $exe).VersionInfo.ProductVersion -ne $previous){throw 'Baseline installation failed'}
[void][IO.Directory]::CreateDirectory($profileDir)
$config="$profileDir\settings.json"
'{"version":1,"rows":7}' | Set-Content $config
$hash=(Get-FileHash $config).Hash
Invoke-InstallCase upgrade /i $new 0
foreach($step in 'upgrade','downgrade'){
    if($step -eq 'downgrade'){Invoke-InstallCase downgrade /i $baseline 1603}
    if((Get-Item $exe).VersionInfo.ProductVersion -ne $current -or (Get-FileHash $config).Hash -ne $hash){throw "Unexpected state after $step"}
}
Invoke-InstallCase uninstall /x $new 0
if((Test-Path $exe) -or (Get-FileHash $config).Hash -ne $hash){throw 'Uninstall isolation failed'}
'MSI lifecycle passed'
