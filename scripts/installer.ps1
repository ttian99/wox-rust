param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference='Stop'
$dir=(Resolve-Path $Directory).Path
$version=(Get-Item "$dir/wox-rust.exe").VersionInfo.ProductVersion
if($version -notmatch '^\d+\.\d+\.\d+$'){throw 'Expected a stable version'}
$files=Import-Csv "$dir.csv"
$stage=New-Item -ItemType Directory "$dir-build-$([guid]::NewGuid())"
Push-Location $stage.FullName
try{
$ddf=@('.OPTION EXPLICIT','.Set CabinetNameTemplate=payload.cab','.Set DiskDirectoryTemplate=.','.Set Cabinet=on','.Set Compress=on','.Set CompressionType=MSZIP','.Set MaxDiskSize=0')
$i=0
foreach($item in $files){
 $i++
 $file=Join-Path $dir $item.Name
 if((Get-FileHash $file).Hash -ne $item.SHA256){throw "Payload changed: $file"}
 Copy-Item -LiteralPath $file -Destination "F$i"
 $ddf+="F$i"
}
$ddf|Set-Content payload.ddf -Encoding ascii
makecab /F payload.ddf |Out-Null
if($LASTEXITCODE){throw 'Cabinet failed'}
$wi=New-Object -ComObject WindowsInstaller.Installer
$db=$wi.OpenDatabase("$pwd/package.msi",3)
function Invoke-MsiQuery([string]$sql){
 try{$view=$db.OpenView($sql.Replace('~',[char]96));$view.Execute();$view.Close()}
 catch{throw "$sql $_"}
}
function Add-MsiRow([string]$table,[string]$columns,[string]$values){
 $cols=($columns.Split(',')|ForEach-Object{"~$_~"}) -join ','
 Invoke-MsiQuery "INSERT INTO ~$table~ ($cols) VALUES ($values)"
}
$sum=$db.SummaryInformation(20)
$sum.Property(2)='Installation Database'
$sum.Property(3)='Wox Rust'
$sum.Property(4)='Wox Rust'
$sum.Property(7)='x64;1033'
$sum.Property(9)=[guid]::NewGuid().ToString('B').ToUpperInvariant()
$sum.Property(14)=500
# Compressed source and no elevation requirement.
$sum.Property(15)=10
$sum.Property(18)='Wox Rust'
$sum.Persist()
Invoke-MsiQuery 'CREATE TABLE ~Property~ (~Property~ CHAR(72) NOT NULL, ~Value~ CHAR(0) NOT NULL LOCALIZABLE PRIMARY KEY ~Property~)'
# Keep the UpgradeCode stable and use a new ProductCode for each major upgrade.
$props=@{
 ProductCode='{5F275FCF-B785-40F4-9D60-31B3A832D9E5}'
 UpgradeCode='{C2726377-A029-4502-A022-081DD8A545AA}'
 ProductName='Wox Rust'
 ProductLanguage='1033'
 Manufacturer='Wox Rust'
 ProductVersion=$version
 INSTALLLEVEL='1'
 SecureCustomProperties='WOXOLDER;WOXNEWER'
}
foreach($key in $props.Keys){Add-MsiRow Property 'Property,Value' "'$key','$($props[$key])'"}
# Remove older versions within the installation transaction. Never remove a newer version.
Invoke-MsiQuery 'CREATE TABLE ~Upgrade~ (~UpgradeCode~ CHAR(38) NOT NULL, ~VersionMin~ CHAR(20), ~VersionMax~ CHAR(20), ~Language~ CHAR(255), ~Attributes~ LONG NOT NULL, ~Remove~ CHAR(255), ~ActionProperty~ CHAR(72) NOT NULL PRIMARY KEY ~UpgradeCode~, ~VersionMin~, ~VersionMax~, ~Language~, ~Attributes~)'
Add-MsiRow Upgrade 'UpgradeCode,VersionMax,Attributes,ActionProperty' "'$($props.UpgradeCode)','$version',0,'WOXOLDER'"
Add-MsiRow Upgrade 'UpgradeCode,VersionMin,Attributes,ActionProperty' "'$($props.UpgradeCode)','$version',2,'WOXNEWER'"
Invoke-MsiQuery 'CREATE TABLE ~LaunchCondition~ (~Condition~ CHAR(255) NOT NULL, ~Description~ CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY ~Condition~)'
Add-MsiRow LaunchCondition 'Condition,Description' "'Installed OR NOT WOXNEWER','A newer version of Wox Rust is already installed.'"
Invoke-MsiQuery 'CREATE TABLE ~Directory~ (~Directory~ CHAR(72) NOT NULL, ~Directory_Parent~ CHAR(72), ~DefaultDir~ CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY ~Directory~)'
Add-MsiRow Directory 'Directory,DefaultDir' "'TARGETDIR','SourceDir'"
foreach($row in @("'LocalAppDataFolder','TARGETDIR','.'","'Programs','LocalAppDataFolder','Programs'","'INSTALLDIR','Programs','WoxRust'","'ProgramMenuFolder','TARGETDIR','.'")){
 Add-MsiRow Directory 'Directory,Directory_Parent,DefaultDir' $row
}
Invoke-MsiQuery 'CREATE TABLE ~Feature~ (~Feature~ CHAR(38) NOT NULL, ~Feature_Parent~ CHAR(38), ~Title~ CHAR(64) LOCALIZABLE, ~Description~ CHAR(255) LOCALIZABLE, ~Display~ SHORT, ~Level~ SHORT NOT NULL, ~Directory_~ CHAR(72), ~Attributes~ SHORT NOT NULL PRIMARY KEY ~Feature~)'
Add-MsiRow Feature 'Feature,Title,Level,Directory_,Attributes' "'Main','Wox Rust',1,'INSTALLDIR',0"
Invoke-MsiQuery 'CREATE TABLE ~Component~ (~Component~ CHAR(72) NOT NULL, ~ComponentId~ CHAR(38), ~Directory_~ CHAR(72) NOT NULL, ~Attributes~ SHORT NOT NULL, ~Condition~ CHAR(255), ~KeyPath~ CHAR(72) PRIMARY KEY ~Component~)'
Add-MsiRow Component 'Component,ComponentId,Directory_,Attributes,KeyPath' "'Launcher','{02365B0E-E6C4-4480-BD82-D8121F8E938B}','INSTALLDIR',260,'UserKey'"
Invoke-MsiQuery 'CREATE TABLE ~Registry~ (~Registry~ CHAR(72) NOT NULL, ~Root~ SHORT NOT NULL, ~Key~ CHAR(255) NOT NULL LOCALIZABLE, ~Name~ CHAR(255) LOCALIZABLE, ~Value~ CHAR(0) LOCALIZABLE, ~Component_~ CHAR(72) NOT NULL PRIMARY KEY ~Registry~)'
Add-MsiRow Registry 'Registry,Root,Key,Name,Value,Component_' "'UserKey',1,'Software\WoxRust','InstallDir','[INSTALLDIR]','Launcher'"
Invoke-MsiQuery 'CREATE TABLE ~FeatureComponents~ (~Feature_~ CHAR(38) NOT NULL, ~Component_~ CHAR(72) NOT NULL PRIMARY KEY ~Feature_~, ~Component_~)'
Add-MsiRow FeatureComponents 'Feature_,Component_' "'Main','Launcher'"
Invoke-MsiQuery 'CREATE TABLE ~File~ (~File~ CHAR(72) NOT NULL, ~Component_~ CHAR(72) NOT NULL, ~FileName~ CHAR(255) NOT NULL LOCALIZABLE, ~FileSize~ LONG NOT NULL, ~Version~ CHAR(72), ~Language~ CHAR(20), ~Attributes~ SHORT, ~Sequence~ SHORT NOT NULL PRIMARY KEY ~File~)'
$i=0
foreach($item in $files){
 $i++
 $name=$item.Name
 if($name -eq 'wox-rust.exe'){$exe="F$i"}
 Add-MsiRow File 'File,Component_,FileName,FileSize,Attributes,Sequence' "'F$i','Launcher','F$i.dat|$name',$($item.Length),16384,$i"
}
Invoke-MsiQuery 'CREATE TABLE ~Media~ (~DiskId~ SHORT NOT NULL, ~LastSequence~ SHORT NOT NULL, ~DiskPrompt~ CHAR(64) LOCALIZABLE, ~Cabinet~ CHAR(255), ~VolumeLabel~ CHAR(32), ~Source~ CHAR(72) PRIMARY KEY ~DiskId~)'
Add-MsiRow Media 'DiskId,LastSequence,Cabinet' "1,$i,'#payload.cab'"
$view=$db.OpenView('INSERT INTO ~_Streams~ (~Name~, ~Data~) VALUES (?, ?)'.Replace('~',[char]96))
$rec=$wi.CreateRecord(2)
$rec.StringData(1)='payload.cab'
$rec.SetStream(2,"$pwd/payload.cab")
$view.Execute($rec)
$view.Close()
Invoke-MsiQuery 'CREATE TABLE ~Shortcut~ (~Shortcut~ CHAR(72) NOT NULL, ~Directory_~ CHAR(72) NOT NULL, ~Name~ CHAR(128) NOT NULL LOCALIZABLE, ~Component_~ CHAR(72) NOT NULL, ~Target~ CHAR(72) NOT NULL, ~Arguments~ CHAR(255), ~Description~ CHAR(255) LOCALIZABLE, ~Hotkey~ SHORT, ~Icon_~ CHAR(72), ~IconIndex~ SHORT, ~ShowCmd~ SHORT, ~WkDir~ CHAR(72) PRIMARY KEY ~Shortcut~)'
Add-MsiRow Shortcut 'Shortcut,Directory_,Name,Component_,Target,WkDir' "'Launch','ProgramMenuFolder','WoxRust|Wox Rust','Launcher','[#$exe]','INSTALLDIR'"
foreach($table in 'InstallExecuteSequence','AdminExecuteSequence'){
 Invoke-MsiQuery "CREATE TABLE ~$table~ (~Action~ CHAR(72) NOT NULL, ~Condition~ CHAR(255), ~Sequence~ SHORT PRIMARY KEY ~Action~)"
 $actions=if($table -eq 'InstallExecuteSequence'){
 'FindRelatedProducts LaunchConditions CostInitialize FileCost CostFinalize InstallValidate InstallInitialize RemoveExistingProducts ProcessComponents UnpublishFeatures RemoveShortcuts RemoveRegistryValues RemoveFiles InstallFiles CreateShortcuts WriteRegistryValues RegisterUser RegisterProduct PublishFeatures PublishProduct InstallFinalize'
 }else{'CostInitialize FileCost CostFinalize InstallValidate InstallInitialize InstallAdminPackage InstallFiles InstallFinalize'}
 $seq=0
 foreach($action in $actions.Split(' ')){
  $seq+=100
  Add-MsiRow $table 'Action,Sequence' "'$action',$seq"
 }
}
$db.Commit()
Copy-Item package.msi "$dir.msi" -Force
$hash=(Get-FileHash "$dir.msi").Hash
"$hash  $(Split-Path $dir -Leaf).msi"|Set-Content "$dir.msi.sha256" -Encoding ascii
Get-Item "$dir.msi"|Select-Object Name,Length
}finally{Pop-Location}
