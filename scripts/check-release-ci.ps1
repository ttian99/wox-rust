param(
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$Commit,
    [Parameter(Mandatory)][ValidatePattern('^v\d+\.\d+\.\d+$')][string]$Tag,
    [switch]$IncludeTag
)
$ErrorActionPreference='Stop'
$manifest=Get-Content "$PSScriptRoot/../Cargo.toml" -Raw
if($manifest -notmatch '(?m)^version\s*=\s*"([\d.]+)"' -or "v$($Matches[1])" -cne $Tag){throw 'Version/tag mismatch'}
if((git -C "$PSScriptRoot/.." rev-parse HEAD) -ne $Commit){throw 'Checkout mismatch'}
$headers=@{Accept='application/vnd.github+json'}
if($env:GH_TOKEN){$headers.Authorization="Bearer $env:GH_TOKEN"}
$url='https://api.github.com/repos/ttian99/wox-rust/actions/workflows/windows.yml/runs'
$runs=(Invoke-RestMethod "$url`?event=push&head_sha=$Commit" -Headers $headers).workflow_runs
$refs=@('main')
if($IncludeTag){$refs+=$Tag}
foreach($ref in $refs){
    $run=$runs | Where-Object {$_.head_branch -ceq $ref -and $_.head_sha -eq $Commit -and $_.event -eq 'push'} | Sort-Object id -Descending | Select-Object -First 1
    if(!$run -or $run.conclusion -ne 'success'){throw "Missing successful Windows push CI for $ref at $Commit"}
    $run | Select-Object id,head_branch,head_sha,html_url
}
