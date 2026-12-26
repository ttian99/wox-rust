param([string]$Directory='target/p20/release')
$ErrorActionPreference='Stop'
$exe=(Resolve-Path "$Directory/wox-rust.exe").Path
$root=(New-Item -Type Directory "target/m3-test-recovery-$([guid]::NewGuid())").FullName
$profileDir=(New-Item -Type Directory "$root/WoxRust").FullName
$settings="$profileDir/settings.json"
'{"version":1,"hotkey":"Ctrl+Alt+Shift+J","font":19,"clips":false,"check_updates":false}'|Set-Content $settings
$initial=(Get-FileHash $settings).Hash
$previous=$env:LOCALAPPDATA
try{
    $env:LOCALAPPDATA=$root
    foreach($mode in '--diagnostics','--disable-plugins','--safe-mode','--reset-theme'){
        $arguments=@('--verify-window',$mode)
        if($mode -eq '--diagnostics'){$arguments=@($mode)}
        elseif($mode -ne '--reset-theme'){$arguments+='--smoke'}
        $child=Start-Process $exe -ArgumentList $arguments -PassThru -WindowStyle Hidden
        if(!$child.WaitForExit(15000)){throw "$mode timed out"}
        if($child.ExitCode){throw "$mode exit $($child.ExitCode)"}
        if($mode -ne '--reset-theme' -and (Get-FileHash $settings).Hash -ne $initial){throw 'Unexpected configuration change'}
        "$mode passed"
    }
    $cfg=Get-Content $settings -Raw|ConvertFrom-Json
    if($cfg.font -ne 17 -or $cfg.hotkey -ne 'Ctrl+Alt+Shift+J' -or !(Test-Path "$profileDir/diagnostics.txt") -or !(Test-Path "$profileDir/settings.bak")){throw 'Recovery failed'}
}finally{$env:LOCALAPPDATA=$previous}
