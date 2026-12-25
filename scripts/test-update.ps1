# Exercise the embedded verifier using a throwaway key, never the release key.
$ErrorActionPreference='Stop'
$stage=(New-Item -Type Directory -Path "$PSScriptRoot/../target/update-test-$([guid]::NewGuid())").FullName
$rsa=[Security.Cryptography.RSA]::Create(3072)
function Assert-Verification([int]$Expected){
    $code=Get-Content "$PSScriptRoot/../src/update.ps1" -Raw
    & "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command $code
    if($LASTEXITCODE -ne $Expected){throw "Expected $Expected, got $LASTEXITCODE"}
}
try{
    $env:WOX_MODE='verify'
    $env:WOX_VERSION='1.5.0'
    $env:WOX_STAGE=$stage
    $env:WOX_MODULUS=[Convert]::ToBase64String($rsa.ExportParameters($false).Modulus)
    foreach($ext in 'zip','msi'){
        $env:WOX_PACKAGE="WoxRust-1.5.0-windows-x64.$ext"
        $path=Join-Path $stage $env:WOX_PACKAGE
        [IO.File]::WriteAllText($path,'fixture')
        $env:WOX_SIZE='7'
        $line="$((Get-FileHash $path).Hash)  $env:WOX_PACKAGE"
        [IO.File]::WriteAllText("$path.sha256",$line)
        $sig=$rsa.SignData([Text.Encoding]::ASCII.GetBytes($line),[Security.Cryptography.HashAlgorithmName]::SHA256,[Security.Cryptography.RSASignaturePadding]::Pkcs1)
        Assert-Verification 23
        [IO.File]::WriteAllBytes("$path.sig",$sig)
        Assert-Verification 0
        [IO.File]::WriteAllText($path,'changed')
        Assert-Verification 23
        [IO.File]::WriteAllText("$path.sha256","$((Get-FileHash $path).Hash)  $env:WOX_PACKAGE")
        Assert-Verification 23
        "$ext verifier OK"
    }
}finally{$rsa.Dispose()}
exit 0
