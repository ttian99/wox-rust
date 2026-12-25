# PowerShell 7. Never print the private key or include it in build artifacts.
param([switch]$Initialize,[string]$Base)
$ErrorActionPreference='Stop'
$public=Join-Path $PSScriptRoot '../src/update-key.txt'
$dir=Join-Path $env:LOCALAPPDATA 'WoxRustSigning'
$key=Join-Path $dir 'release.pk8.dpapi'
$rsa=[Security.Cryptography.RSA]::Create(3072)
try {
    if($Initialize){
        if((Test-Path $public) -or (Test-Path $key)){throw 'Existing signing identity; refusing to replace'}
        [void][IO.Directory]::CreateDirectory($dir)
        $sealed=[Security.Cryptography.ProtectedData]::Protect($rsa.ExportPkcs8PrivateKey(),$null,'CurrentUser')
        $out=[IO.File]::Open($key,'CreateNew','Write')
        try{$out.Write($sealed)}finally{$out.Dispose()}
        [IO.File]::WriteAllText($public,[Convert]::ToBase64String($rsa.ExportParameters($false).Modulus))
        return
    }
    if(!$Base){throw 'Specify the release base path without extension'}
    $bytes=if($env:WOX_SIGNING_PKCS8){[Convert]::FromBase64String($env:WOX_SIGNING_PKCS8)}else{
        [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($key),$null,'CurrentUser')
    }
    $used=0
    $rsa.ImportPkcs8PrivateKey([byte[]]$bytes,[ref]$used)
    if([Convert]::ToBase64String($rsa.ExportParameters($false).Modulus) -cne [IO.File]::ReadAllText($public).Trim()){throw 'Signing key mismatch'}
    foreach($ext in 'zip','msi'){
        $file=Get-Item -LiteralPath "$Base.$ext"
        $hash=(Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
        $line="$hash  $($file.Name)"
        if([IO.File]::ReadAllText("$file.sha256").TrimEnd() -cne $line){throw 'Checksum mismatch'}
        $sig=$rsa.SignData([Text.Encoding]::ASCII.GetBytes($line),[Security.Cryptography.HashAlgorithmName]::SHA256,[Security.Cryptography.RSASignaturePadding]::Pkcs1)
        [IO.File]::WriteAllBytes("$file.sig",$sig)
    }
}finally{$rsa.Dispose()}
