$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead($env:WOX_ARCHIVE)
try {
    if ($zip.Entries.Count -ne 2) { throw 'Expected manifest and executable' }
    foreach ($entry in $zip.Entries) {
        $name = $entry.FullName
        if ($name -ceq 'plugin.json') { $limit = 16384 }
        elseif ($name -cmatch '\A[A-Za-z0-9_-]{1,64}\.exe\z' -and $name -notmatch '^(con|prn|aux|nul|com[0-9]|lpt[0-9])\.') { $limit = 32MB }
        else { throw 'Unexpected entry' }
        if ($entry.Length -gt $limit) { throw 'Entry too large' }
        $source = $entry.Open()
        $dest = [IO.File]::Open([IO.Path]::Combine($env:WOX_STAGE,$name), 'CreateNew', 'Write')
        try {
            $buf = New-Object byte[] 65536
            while (($n = $source.Read($buf,0,$buf.Length)) -gt 0) {
                if ($dest.Length + $n -gt $limit) { throw 'Output too large' }
                $dest.Write($buf,0,$n)
            }
            if ($dest.Length -ne $entry.Length) { throw 'Incomplete entry' }
        } finally { $dest.Dispose(); $source.Dispose() }
    }
} finally { $zip.Dispose() }
