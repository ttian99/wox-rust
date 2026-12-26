$ErrorActionPreference='Stop'
. "$PSScriptRoot/release-inventory.ps1"
$files=@(Get-ChildItem "$PSScriptRoot/*.ps1" | Select-Object -First 9)
$assets=@(foreach($f in $files){
    [pscustomobject]@{name=$f.Name;size=$f.Length;digest="sha256:$((Get-FileHash $f.FullName).Hash)";state='uploaded'}
})
if(@(Get-MissingAssets $files $assets).Count){throw 'Complete set rejected'}
if((Get-MissingAssets $files $assets[1..8]).Name -cne $files[0].Name){throw 'Wrong missing asset'}
foreach($mode in 'duplicate','extra','digest'){
    $bad=@($assets)
    switch($mode){
        duplicate {$bad+=$assets[0]}
        extra {$bad+=[pscustomobject]@{name='other'}}
        digest {$bad[0].digest='wrong'}
    }
    $rejected=$false
    try{Get-MissingAssets $files $bad}catch{$rejected=$true}
    if(!$rejected){throw "Accepted $mode"}
}
'Release inventory passed'
