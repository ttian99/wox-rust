param([string]$Label="baseline",[ValidateRange(1000,50000)][int]$Cycles=1000,[switch]$NoIme,[switch]$Enforce,[string]$BuiltTest)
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
New-Item -Type Directory -Force "$build/release/deps" | Out-Null
Copy-Item target/sdk/dll/Everything64.dll "$build/release/deps" -Force
if($BuiltTest){
 if($BuiltTest -notmatch '^wox_rust-[0-9a-f]{16}\.exe$'){throw 'Expected release test filename'}
 & "$build/release/deps/$BuiltTest" desktop_test::stability --ignored --nocapture | Out-Host
}else{
 cargo test --release --locked --offline desktop_test::stability -- --ignored --nocapture
}
if($LASTEXITCODE){throw 'benchmark failed'}
$data=Import-Csv $env:WOX_MEASURE | Select-Object -Skip 1
$limits=@{wake_us=20000;app_us=15000;file_us=80000;private_bytes=20000000}
$failures=@()
foreach($key in 'wake_us' ,'app_us','file_us','show_us','focus_us','paint_us','handles','gdi','user','private_bytes'){
 $values=@($data|Where-Object {$_.$key}|ForEach-Object {[int]$_.$key})
 $expected=if($key -eq 'file_us'){[math]::Floor($Cycles/10)}else{$Cycles}
 if($values.Count -ne $expected){throw "Missing samples: $key"}
 $sorted=$values|Sort-Object
 $median=($sorted[[int][math]::Floor(($values.Count-1)/2)]+$sorted[[int][math]::Floor($values.Count/2)])/2
 $p95=$sorted[[int][math]::Ceiling($values.Count*0.95)-1]
 $actual=if($key -eq 'private_bytes'){$median}else{$p95}
 if($limits.ContainsKey($key) -and $actual -gt $limits[$key]){$failures+="$key=$actual"}
 "$key n=$($values.Count) median=$median p95=$p95 max=$($sorted[-1]) first=$($values[0]) last=$($values[-1])"
}
$peak=$data|Sort-Object {[int]$_.wake_us} -Descending|Select-Object -First 1
"peak cycle=$($peak.iteration) show=$($peak.show_us) focus=$($peak.focus_us) pump+paint=$($peak.paint_us) us"
if($data.Count -ne $Cycles){throw "Missing samples"}
$growthFailures=''
$previous=$data[0]
foreach($sample in $data){
 if([math]::Abs([long]$sample.private_bytes-[long]$previous.private_bytes) -gt 4MB){
   "Memory step at cycle $($sample.iteration): $($previous.private_bytes) -> $($sample.private_bytes), handles $($previous.handles) -> $($sample.handles)"
 }
 $previous=$sample
}
if($Cycles -ge 3000){
 foreach($metric in 'handles','gdi','user','private_bytes'){
 $early=($data[100..299]|Measure-Object -Property $metric -Average).Average
 $late=($data[-200..-1]|Measure-Object -Property $metric -Average).Average
 $limit=if($metric -eq 'private_bytes'){4MB}else{16}
 "$metric growth=$([math]::Round($late-$early,2))"
 if($late-$early -gt $limit){$growthFailures+=" $metric"}
 }
}
if($growthFailures){throw "Resource growth:$growthFailures. Threshold misses: $failures"}
if($failures.Count){
 if($Enforce){throw "P19 limits exceeded: $failures"}
 Write-Warning "P19 limits exceeded: $failures"
}
}finally{$env:WOX_CYCLES=$oldCycles;$env:LOCALAPPDATA=$prev;$env:WOX_MEASURE=$oldMeasure;$env:WOX_TEST_NO_IME=$oldIme}
