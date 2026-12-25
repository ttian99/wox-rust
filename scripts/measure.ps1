param([string]$Label="baseline",[ValidateRange(1000,50000)][int]$Cycles=1000,[switch]$NoIme)
$ErrorActionPreference="Stop"
Set-Location "$PSScriptRoot/.."
$prev=$env:LOCALAPPDATA
$oldCycles=$env:WOX_CYCLES
$oldIme=$env:WOX_TEST_NO_IME
$oldMeasure=$env:WOX_MEASURE
try{
$env:LOCALAPPDATA=(New-Item -ItemType Directory -Path "target/bench-$([guid]::NewGuid())").FullName
$env:WOX_CYCLES="$Cycles"
$env:WOX_TEST_NO_IME=if($NoIme){"1"}else{$null}
$env:WOX_MEASURE="$pwd/target/$Label.csv"
$build=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{"target"}
Copy-Item target/sdk/dll/Everything64.dll "$build/release/deps" -Force
cargo test --release --locked --offline desktop_test::stability -- --ignored --nocapture
if($LASTEXITCODE){throw 'benchmark failed'}
$data=Import-Csv $env:WOX_MEASURE | Select-Object -Skip 1
foreach($key in 'wake_us','app_us','file_us','handles','gdi','user','private_bytes'){
 $values=@($data|Where-Object {$_.$key}|ForEach-Object {[int]$_.$key})
 $sorted=$values|Sort-Object
 "$key n=$($values.Count) median=$($sorted[$values.Count/2-1]) p95=$($sorted[$values.Count*0.95-1]) max=$($sorted[-1]) first=$($values[0]) last=$($values[-1])"
}
if($data.Count -ne $Cycles){throw "Missing samples"}
if($Cycles -ge 3000){
 foreach($metric in 'handles','gdi','user','private_bytes'){
 $early=($data[100..299]|Measure-Object -Property $metric -Average).Average
 $late=($data[-200..-1]|Measure-Object -Property $metric -Average).Average
 $limit=if($metric -eq 'private_bytes'){4MB}else{16}
 "$metric growth=$([math]::Round($late-$early,2))"
 if($late-$early -gt $limit){throw "Resource growth: $metric"}
 }
}
}finally{$env:WOX_CYCLES=$oldCycles;$env:LOCALAPPDATA=$prev;$env:WOX_MEASURE=$oldMeasure;$env:WOX_TEST_NO_IME=$oldIme}
