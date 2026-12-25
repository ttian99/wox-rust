$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$root=(New-Item -ItemType Directory "target/drop-$([guid]::NewGuid())").FullName
$old=$env:WOX_DROP_TEST
try {
    $env:WOX_DROP_TEST=$root
    cargo test --offline --locked panel::shell_drop_and_locate -- --ignored --exact
    if($LASTEXITCODE){throw 'Shell transfer failed'}
    $shell=New-Object -ComObject Shell.Application
    for($n=0;$n -lt 50;$n++){
        Start-Sleep -Milliseconds 200
        foreach($window in $shell.Windows()){
            if($window.Document.Folder.Self.Path -ne $root){continue}
            $selected=$window.Document.SelectedItems()
            if($selected.Count -eq 1 -and $selected.Item(0).Path -eq "$root\文档 sample.txt"){
                'Explorer selected the source. Shell copy and original verified.'
                return
            }
        }
    }
    throw 'Explorer did not report the expected selection'
} finally { $env:WOX_DROP_TEST=$old }
