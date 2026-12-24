param([switch]$ActivateCalculator)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot/.."
$exe=(Resolve-Path target/package/D03-standard/wox-rust.exe).Path
function Test-WoxProbe([string]$Path,[string]$Option,[int]$Expected=0,[int]$Wait=5000){
    $process=Start-Process -FilePath $Path -ArgumentList $Option -WindowStyle Hidden -PassThru
    if(!$process.WaitForExit($Wait)){
        $process.Kill()
        $process.WaitForExit()
        if($Wait -eq 0){return}
        throw "Timeout $Option"
    }
    "$Option exit=$($process.ExitCode)"
    if($process.ExitCode -ne $Expected){throw "Unexpected exit $Option"}
}
Test-WoxProbe $exe --sqlite
Test-WoxProbe $exe --pinyin
Test-WoxProbe $exe --smoke
$isolated=New-Item -ItemType Directory -Path "target/check-$([guid]::NewGuid())"
$copy=Join-Path $isolated.FullName 'test.exe'
Copy-Item $exe $copy
Test-WoxProbe $copy --everything 20
Test-WoxProbe $exe --everything 0 0
Test-WoxProbe $exe --everything
$menus=@([Environment]::GetFolderPath('Programs'),[Environment]::GetFolderPath('CommonPrograms'))
$links=@(Get-ChildItem -LiteralPath $menus -Filter *.lnk -Recurse -File)
$paths=@(Get-ChildItem 'HKLM:\Software\Microsoft\Windows\CurrentVersion\App Paths','HKCU:\Software\Microsoft\Windows\CurrentVersion\App Paths' -ErrorAction SilentlyContinue)
$shell=New-Object -ComObject Shell.Application
$apps=$shell.NameSpace('shell:AppsFolder').Items()
"Start menu=$($links.Count) App Paths=$($paths.Count) AppsFolder=$($apps.Count)"
if(!$links.Count -or !$paths.Count -or !$apps.Count){throw 'Empty source'}
$shortcut=(New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $isolated.FullName 'sample.lnk'))
$shortcut.TargetPath="$env:SystemRoot\System32\cmd.exe"
$shortcut.Arguments='/d /c exit 17'
$shortcut.WorkingDirectory=$isolated.FullName
$shortcut.Save()
$proc=Start-Process $shortcut.FullName -PassThru -WindowStyle Hidden -Wait
"Shortcut exit=$($proc.ExitCode)"
if($proc.ExitCode -ne 17){throw 'Shortcut failed'}
if($ActivateCalculator){
    $id='Microsoft.WindowsCalculator_8wekyb3d8bbwe!App'
    $app=$apps | Where-Object Path -eq $id | Select-Object -First 1
    if(!$app){throw 'Calculator unavailable'}
    $app.InvokeVerb()
    Start-Sleep -Seconds 2
    Get-Process -Name CalculatorApp,Calculator -ErrorAction SilentlyContinue | Select-Object Name,Id
}
