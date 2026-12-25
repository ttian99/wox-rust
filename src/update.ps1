$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName System.Net.Http
[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
$handler=[Net.Http.HttpClientHandler]::new()
$handler.AllowAutoRedirect=$false
$client=[Net.Http.HttpClient]::new($handler)
$client.DefaultRequestHeaders.UserAgent.ParseAdd('WoxRust-Updater/1')
$client.Timeout=[TimeSpan]::FromSeconds(15)
$deadline=[DateTime]::UtcNow.AddMinutes(2)
function Receive-Update([uri]$Url,[IO.Stream]$OutputStream,[long]$Limit,[bool]$Progress){
    for($i=0;$i -lt 4;$i++){
        if($Url.Scheme -ne 'https' -or !$Url.IsDefaultPort -or $Url.Host -notin @('api.github.com','github.com','release-assets.githubusercontent.com','objects.githubusercontent.com')){throw 'origin'}
        $response=$client.GetAsync($Url,[Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
        try {
            if([int]$response.StatusCode -in 301,302,303,307,308){$Url=[uri]::new($Url,$response.Headers.Location);continue}
            if([int]$response.StatusCode -ne 200 -or $response.Content.Headers.ContentLength -gt $Limit){throw 'response'}
            $stream=$response.Content.ReadAsStreamAsync().GetAwaiter().GetResult()
            $buf=[byte[]]::new(65536)
            $last=-1
            while($true){
                $task=$stream.ReadAsync($buf,0,$buf.Length)
                if(!$task.Wait(15000) -or [DateTime]::UtcNow -gt $deadline){throw 'timeout'}
                $n=$task.Result
                if(!$n){break}
                if($OutputStream.Length+$n -gt $Limit){throw 'size'}
                $OutputStream.Write($buf,0,$n)
                if($Progress){
                    $pct=[int](100*$OutputStream.Length/$Limit)
                    if($pct -ne $last){[Console]::WriteLine($pct);$last=$pct}
                }
            }
            return
        }finally{$response.Dispose()}
    }
    throw 'redirect'
}
if($env:WOX_MODE -eq 'latest'){
    $memory=[IO.MemoryStream]::new()
    Receive-Update 'https://api.github.com/repos/ttian99/wox-rust/releases/latest' $memory 1048576 $false
    [Console]::Write([Text.Encoding]::UTF8.GetString($memory.ToArray()))
    exit 0
}

$name=$env:WOX_PACKAGE
$version=$env:WOX_VERSION
if($version -cnotmatch '\A[0-9]+\.[0-9]+\.[0-9]+\z' -or $name -cnotin @("WoxRust-$version-windows-x64.zip","WoxRust-$version-windows-x64.msi")){exit 23}
$package=[IO.Path]::Combine($env:WOX_STAGE,$name)
if($env:WOX_MODE -eq 'fetch'){
    foreach($suffix in '.sig','.sha256',''){
        $limit=if($suffix){1024}else{[long]$env:WOX_SIZE}
        $file=[IO.File]::Open("$package$suffix",'CreateNew','Write')
        try {
            Receive-Update "https://github.com/ttian99/wox-rust/releases/download/v$version/$name$suffix" $file $limit ($suffix -eq '')
        }finally{$file.Dispose()}
    }
}

try {
    $stream=[IO.File]::Open($package,'Open','Read','Read')
    if($stream.Length -ne [long]$env:WOX_SIZE -or $stream.Length -gt 5000000){throw 'length'}
    foreach($suffix in '.sha256','.sig'){
        if((Get-Item -LiteralPath "$package$suffix").Length -gt 1024){throw 'metadata'}
    }
    $hash=(Get-FileHash -InputStream $stream -Algorithm SHA256).Hash
    $line="$hash  $name"
    if([IO.File]::ReadAllText("$package.sha256").TrimEnd() -cne $line){throw 'digest'}
    $rsa=[Security.Cryptography.RSACryptoServiceProvider]::new()
    $rsa.PersistKeyInCsp=$false
    $rsa.FromXmlString("<RSAKeyValue><Modulus>$env:WOX_MODULUS</Modulus><Exponent>AQAB</Exponent></RSAKeyValue>")
    $sig=[IO.File]::ReadAllBytes("$package.sig")
    if(!$rsa.VerifyData([Text.Encoding]::ASCII.GetBytes($line),'SHA256',$sig)){throw 'signature'}
} catch {exit 23}
if($env:WOX_MODE -ne 'apply'){exit 0}

# The verified stream stays locked until the installer exits or extraction finishes.
$exe=$env:WOX_EXE
$dir=[IO.Path]::GetDirectoryName($exe)
$stage=$env:WOX_STAGE
$backup=Join-Path $stage 'backup'
$next=Join-Path $stage 'next'
$changed=@()
$failed=$false
$restart=$false
try {
    $parent=Get-Process -Id ([int]$env:WOX_PARENT) -ErrorAction SilentlyContinue
    [Console]::WriteLine('READY')
    if($parent -and !$parent.WaitForExit(30000)){throw 'Still running'}
    $restart=$true
    if($name.EndsWith('.msi')){
        $msi=Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList @('/i',('"'+$package+'"'),'/norestart') -PassThru -Wait
        if($msi.ExitCode -notin 0,3010){throw 'Installation cancelled or failed'}
    }else{
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $files=@('Everything64.dll','LICENSE.txt','README.txt','THIRD-PARTY.txt','wox-rust.exe')
        [void][IO.Directory]::CreateDirectory($backup)
        [void][IO.Directory]::CreateDirectory($next)
        $archive=[IO.Compression.ZipFile]::OpenRead($package)
        try {
            if($archive.Entries.Count -ne $files.Count){throw 'Payload'}
            foreach($file in $files){
                $entry=$archive.GetEntry($file)
                if(!$entry -or $entry.Length -gt 8MB){throw 'Unexpected file'}
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,(Join-Path $next $file))
            }
        }finally{$archive.Dispose()}
        if([Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $next 'wox-rust.exe')).ProductVersion -ne $version){throw 'Version'}
        foreach($file in $files){
            $dest=Join-Path $dir $file
            if([IO.File]::Exists($dest)){
                if([IO.File]::GetAttributes($dest) -band [IO.FileAttributes]::ReparsePoint){throw 'Link'}
                [IO.File]::Copy($dest,(Join-Path $backup $file))
            }
        }
        foreach($file in $files){
            $dest=Join-Path $dir $file
            $temp=Join-Path $dir ("wox-"+[guid]::NewGuid()+".tmp")
            try {
                [IO.File]::Copy((Join-Path $next $file),$temp)
                if([IO.File]::Exists((Join-Path $backup $file))){
                    $original="$temp.bak"
                    [IO.File]::Replace($temp,$dest,$original)
                    $changed+=$file
                    [IO.File]::Delete($original)
                }else{[IO.File]::Move($temp,$dest);$changed+=$file}
            }finally{if([IO.File]::Exists($temp)){[IO.File]::Delete($temp)}}
        }
        $child=Start-Process -FilePath $exe -WorkingDirectory $dir -PassThru
        if($child.WaitForExit(3000) -and $child.ExitCode -ne 0){throw 'Startup failed'}
        $restart=$false
    }
}catch{
    $failed=$true
    foreach($file in $changed){
        $old=Join-Path $backup $file
        $dest=Join-Path $dir $file
        try{
            if([IO.File]::Exists($old)){[IO.File]::Copy($old,$dest,$true)}
            elseif([IO.File]::Exists($dest)){[IO.File]::Delete($dest)}
        }catch{$restart=$false}
    }
}finally{
    if($failed){
        [IO.File]::WriteAllText((Join-Path $stage 'failed.txt'),'Update did not complete. Check the backup and original directory.')
        Add-Type -AssemblyName System.Windows.Forms
        [void][Windows.Forms.MessageBox]::Show("Update failed or cancelled. Check: $stage",'Wox Rust')
    }
    if($restart -and [IO.File]::Exists($exe)){Start-Process -FilePath $exe -WorkingDirectory $dir}
}
