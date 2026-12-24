param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference='Stop'
$msi=(Resolve-Path "$Directory.msi").Path
if((Get-FileHash $msi).Hash -ne ((Get-Content "$msi.sha256") -split ' ')[0]){throw 'MSI hash mismatch'}
$root=(New-Item -ItemType Directory "$PSScriptRoot/../target/msi-check-$([guid]::NewGuid())").FullName
$log="$root\msi.log"
$p=Start-Process "$env:SystemRoot/System32/msiexec.exe" -WindowStyle Hidden -Wait -PassThru -ArgumentList "/a `"$msi`" /qn /norestart TARGETDIR=`"$root\image`" /l*v `"$log`""
if($p.ExitCode){Select-String -Path $log -Pattern 'Return value 3|Error [0-9]+'|Select-Object -Last 6;throw "MSI extraction failed $($p.ExitCode) - $log"}
foreach($item in (Import-Csv "$Directory.csv")){
 $found=@(Get-ChildItem "$root\image" -Recurse -File |Where-Object Name -eq $item.Name)
 if($found.Count -ne 1 -or (Get-FileHash $found[0].FullName).Hash -ne $item.SHA256){throw "MSI payload mismatch $($item.Name)"}
}
'MSI administrative extraction and payload hashes OK'
