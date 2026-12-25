param([Parameter(Mandatory)][string]$Base)
# Signed fixture, isolated destination. Suppress only the message box and relaunch.
$ErrorActionPreference='Stop'
$source=Get-Item "$Base.zip"
$version=(Get-Item "$Base/wox-rust.exe").VersionInfo.ProductVersion
$rsa=[Security.Cryptography.RSA]::Create(3072)
try{
    $env:WOX_MODULUS=[Convert]::ToBase64String($rsa.ExportParameters($false).Modulus)
    $env:WOX_VERSION=$version
    $env:WOX_SIZE=$source.Length
    $env:WOX_PACKAGE=$source.Name
    $env:WOX_MODE='apply'
    $env:WOX_PARENT='2147483647'
    $code=Get-Content "$PSScriptRoot/../src/update.ps1" -Raw
    $code=$code.Replace('[void][Windows.Forms.MessageBox]::Show("Update failed or cancelled. Check: $stage",''Wox Rust'')','$null=0')
    # Exercise the real exit check with a harmless child instead of launching the user's app.
    $code=$code.Replace('Start-Process -FilePath $exe -WorkingDirectory $dir -PassThru','Start-Process "$env:SystemRoot/System32/cmd.exe" -ArgumentList "/d /c exit $env:WOX_TEST_EXIT" -WindowStyle Hidden -PassThru')
    $code=$code.Replace('Start-Process -FilePath $exe -WorkingDirectory $dir','$null=0')
    if($code.Contains('Start-Process -FilePath $exe') -or $code.Contains('MessageBox]')){throw 'Unexpected helper'}
    foreach($case in 'locked','crash','success'){
        $block=$case -ne 'success'
        $env:WOX_TEST_EXIT=if($case -eq 'crash'){42}else{0}
        $stage=(New-Item -Type Directory "$PSScriptRoot/../target/portable-test-$([guid]::NewGuid())").FullName
        $env:WOX_STAGE=$stage
        $dir=(New-Item -Type Directory "$stage/old").FullName
        $env:WOX_EXE="$dir/wox-rust.exe"
        $file=Join-Path $stage $source.Name
        Copy-Item $source.FullName $file
        Copy-Item "$($source.FullName).sha256" "$file.sha256"
        $line=[IO.File]::ReadAllText("$file.sha256").TrimEnd()
        $sig=$rsa.SignData([Text.Encoding]::ASCII.GetBytes($line),[Security.Cryptography.HashAlgorithmName]::SHA256,[Security.Cryptography.RSASignaturePadding]::Pkcs1)
        [IO.File]::WriteAllBytes("$file.sig",$sig)
        $items=Import-Csv "$Base.csv"
        foreach($entry in $items){[IO.File]::WriteAllText("$dir/$($entry.Name)",'old')}
        [IO.File]::WriteAllText("$dir/user.txt",'keep')
        $lock=$null
        if($case -eq 'locked'){$lock=[IO.File]::OpenRead("$dir/README.txt")}
        try{
            & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command $code
            if($LASTEXITCODE){throw "Unexpected exit $LASTEXITCODE"}
        }finally{if($lock){$lock.Dispose()}}
        if((Test-Path "$stage/failed.txt") -ne $block){throw 'Unexpected status'}
        foreach($entry in $items){
            $dest="$dir/$($entry.Name)"
            if($block){if([IO.File]::ReadAllText($dest) -ne 'old'){throw "Rollback failed $dest"}}
            elseif((Get-FileHash $dest).Hash -ne $entry.SHA256){throw "Upgrade failed $dest"}
        }
        if([IO.File]::ReadAllText("$dir/user.txt") -ne 'keep'){throw 'User file changed'}
        "Portable update OK (case=$case)"
    }
}finally{$rsa.Dispose()}
