# Read-only checks. Does not register or uninstall an MSI.
param([string]$Previous='1.5.0',[string]$Current='1.5.1',[string]$PreviousDirectory="$PSScriptRoot/../target/package")
$ErrorActionPreference='Stop'
$installer=New-Object -ComObject WindowsInstaller.Installer
function Read-Column($Database,$Query) {
    $view=$Database.OpenView($Query.Replace('~',[char]96))
    [void]$view.Execute()
    try {
        $row=$view.Fetch()
        if(!$row){throw "Missing row $Query"}
        $row.StringData(1)
    } finally { [void]$view.Close() }
}
function Read-Package($Version) {
    $dir=if($Version -eq $Previous){$PreviousDirectory}else{"$PSScriptRoot/../target/package"}
    $path=(Resolve-Path "$dir/WoxRust-$Version-windows-x64.msi").Path
    if((Get-FileHash $path).Hash -ne ((Get-Content "$path.sha256") -split ' ')[0]){throw "Hash mismatch $Version"}
    $db=$installer.OpenDatabase($path,0)
    $result=@{Database=$db}
    foreach($prop in 'ProductCode','UpgradeCode','ProductVersion'){
        $result[$prop]=Read-Column $db "SELECT ~Value~ FROM ~Property~ WHERE ~Property~='$prop'"
    }
    if($result.ProductVersion -ne $Version){throw 'Unexpected version'}
    $result
}
$old=Read-Package $Previous
$new=Read-Package $Current
if([version]$Previous -ge [version]$Current -or $old.ProductCode -eq $new.ProductCode -or $old.UpgradeCode -ne $new.UpgradeCode){throw 'Invalid upgrade identity'}
foreach($rule in 'WOXOLDER','WOXNEWER'){
    $field=if($rule -eq 'WOXOLDER'){'VersionMax'}else{'VersionMin'}
    $expected=if($rule -eq 'WOXOLDER'){0}else{2}
    $filter="FROM ~Upgrade~ WHERE ~ActionProperty~='$rule' AND ~UpgradeCode~='$($new.UpgradeCode)'"
    if((Read-Column $new.Database "SELECT ~$field~ $filter") -ne $Current -or
       [int](Read-Column $new.Database "SELECT ~Attributes~ $filter") -ne $expected){throw "Invalid $rule"}
}
$last=0
foreach($action in 'FindRelatedProducts','LaunchConditions','InstallInitialize','RemoveExistingProducts','ProcessComponents','InstallFinalize'){
    $seq=[int](Read-Column $new.Database "SELECT ~Sequence~ FROM ~InstallExecuteSequence~ WHERE ~Action~='$action'")
    if($seq -le $last){throw "Invalid sequence at $action"}
    $last=$seq
}
"MSI metadata verified $Previous -> $Current"

foreach($pkg in $old,$new){
    $db=$pkg.Database
    foreach($field in 'ComponentId','Directory_','KeyPath'){
        $sql="SELECT ~$field~ FROM ~Component~ WHERE ~Component~='Launcher'"
        if((Read-Column $db $sql) -ne (Read-Column $old.Database $sql)){throw "Changed component $field"}
    }
    foreach($pair in @('INSTALLDIR Programs WoxRust','Programs LocalAppDataFolder Programs')){
        $id,$parent,$name=$pair.Split(' ')
        $filter="FROM ~Directory~ WHERE ~Directory~='$id'"
        if((Read-Column $db "SELECT ~Directory_Parent~ $filter") -ne $parent -or
           (Read-Column $db "SELECT ~DefaultDir~ $filter") -ne $name){throw "Unsafe folder $id"}
    }
    foreach($query in @("SELECT ~Name~ FROM ~_Tables~ WHERE ~Name~='RemoveFile' OR ~Name~='CustomAction'",
                        "SELECT ~Component~ FROM ~Component~ WHERE ~Directory_~ <> 'INSTALLDIR'")){
        $view=$db.OpenView($query.Replace('~',[char]96))
        [void]$view.Execute()
        try{if($view.Fetch()){throw "Review MSI data access $query"}}finally{[void]$view.Close()}
    }
}
'MSI configuration isolation verified'
