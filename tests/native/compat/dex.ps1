#requires -Version 7.0
# Run from the workspace root. D8 processes only our own synthetic fixture.
param([string]$OutDir,[switch]$Fast,[string]$Replay,[string]$ReplayProfile)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$timer=[Diagnostics.Stopwatch]::StartNew()
. ./env.ps1
if(!$OutDir){$OutDir='out/dex-'+[guid]::NewGuid().ToString('N')}
$d=(New-Item -ItemType Directory "$OutDir/dex-check").FullName
Write-Output "DEX test $d"
$env:TEMP=$env:TMP=$d
$source='tests/native/compat/CallbackFixture.java'
$mode='fresh'
$opt=1
if($Fast){
    # Only the synthetic D8 output is reusable. Recompile Rust on every run.
    $opt=0
    $inputs=@($source,$PSCommandPath,$androidJar,"$buildTools/lib/d8.jar","$buildTools/d8.bat",
              (Get-Command javac.exe).Source,(Get-Command java.exe).Source)
    $hashes=(Get-FileHash -LiteralPath $inputs -Algorithm SHA256).Hash -join '/'
    $key=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($hashes)))
    $cache=Join-Path (Resolve-Path out).Path "dex-fixture-$key"
    foreach($file in Get-ChildItem -LiteralPath $cache -Filter '*.dex' -File -ErrorAction SilentlyContinue){
        if($file.BaseName -cnotmatch '^[0-9A-F]{64}$' -or $file.Length -gt 1MB -or $file.LinkType){continue}
        $bytes=[IO.File]::ReadAllBytes($file.FullName)
        if([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)) -cne $file.BaseName){continue}
        [IO.File]::WriteAllBytes("$d/classes.dex",$bytes)
        $mode='reused'
        break
    }
}
if($mode -eq 'fresh'){
    javac --release 8 -Xlint:-options -g:none -classpath $androidJar -d $d $source
    & "$buildTools/d8.bat" --min-api 21 --lib $androidJar --output $d "$d/CallbackFixture.class"
    if($Fast){
        New-Item -ItemType Directory -Path $cache -Force|Out-Null
        $dest=Join-Path $cache ((Get-FileHash -LiteralPath "$d/classes.dex").Hash+'.dex')
        try{[IO.File]::Copy("$d/classes.dex",$dest,$false)}
        catch [IO.IOException]{if(!(Test-Path -LiteralPath $dest)){throw}}
    }
}
$fixtureMs=$timer.ElapsedMilliseconds
$env:DEX_FIXTURE="$d/classes.dex"
$cfg=@()
$extra=@()
if([bool]$Replay -ne [bool]$ReplayProfile){throw 'Replay requires both a sample directory and a trusted replay profile'}
if($Replay){
    $cfg=@('--cfg','dex_replay')
    $extra=@((Resolve-Path -LiteralPath $Replay).Path,(Resolve-Path -LiteralPath $ReplayProfile).Path)
}
& .tools/rust/bin/rustc.exe --edition=2021 --cfg test_fixture @cfg --target wasm32-unknown-unknown --crate-type cdylib -C panic=abort -C "opt-level=$opt" -C link-arg=--max-memory=33554432 tests/native/compat/dex-check.rs -o "$d/test.wasm"
$compileMs=$timer.ElapsedMilliseconds-$fixtureMs
node tests/native/compat/dex-check.mjs "$d/test.wasm" @extra
$total=$timer.ElapsedMilliseconds
[ordered]@{fixture=$mode;fixtureMs=$fixtureMs;rustMs=$compileMs;runMs=$total-$fixtureMs-$compileMs;totalMs=$total;replay=[bool]$Replay} |
    ConvertTo-Json -Compress | Tee-Object -FilePath "$d/timing.json"
