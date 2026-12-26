function Get-MissingAssets($Files,$Assets){
    if($Files.Count -ne 9 -or @($Files.Name | Sort-Object -Unique).Count -ne 9){throw 'Invalid local inventory'}
    foreach($remote in $Assets){
        if($remote.name -cnotin $Files.Name){throw "Unexpected attachment $($remote.name)"}
    }
    foreach($file in $Files){
        $match=@($Assets|Where-Object name -ceq $file.Name)
        if(!$match.Count){$file;continue}
        if($match.Count -ne 1 -or $match[0].state -ne 'uploaded' -or $match[0].size -ne $file.Length -or
           $match[0].digest -ne "sha256:$((Get-FileHash $file.FullName).Hash)"){throw "Conflict $($file.Name)"}
    }
}
