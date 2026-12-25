#requires -Version 7.0
param([Parameter(Mandatory)][string]$Core)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$false
$project=(Resolve-Path -LiteralPath "$PSScriptRoot/../../..").Path
$corePath=(Resolve-Path -LiteralPath $Core).Path
$testDir=(New-Item -ItemType Directory -Path "$corePath/atc-$([guid]::NewGuid().ToString('N'))").FullName
$env:RD_PROBE_GL=(Resolve-Path -LiteralPath "$corePath/probe-gles.exe").Path
$env:RD_PROBE_DRIVER=(Get-ChildItem "$env:LOCALAPPDATA/Programs/Microsoft VS Code/*/libEGL.dll" |
    Where-Object {Test-Path -LiteralPath "$($_.DirectoryName)/libGLESv2.dll"} |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1).DirectoryName
if(!$env:RD_PROBE_DRIVER){throw 'Missing ANGLE'}
$env:RD_PROBE_SIZE='8x4'
Write-Output $testDir
foreach($op in 1..10){
    $env:RD_PROBE_ATC_CAPS=if($op -ge 8){'1'}else{$null}
    $caseDir=New-Item -ItemType Directory -Path "$testDir/case-$op"
    Copy-Item -LiteralPath "$corePath/probe.wasm" -Destination "$caseDir/probe.wasm"
    Copy-Item -LiteralPath "$corePath/atc.so" -Destination "$caseDir/module0.bin"
    New-Item -ItemType File -Path "$caseDir/dex.txt" | Out-Null
    $plan=@('org.synthetic.atc','/sdcard/synthetic/','libatc.so','@trace-graphics',"libatc.so demo/Atc probe (I)I $op")
    if($op -ne 5){$plan+='@present'}
    $plan|Set-Content -LiteralPath "$caseDir/plan.txt" -Encoding ascii
    Push-Location $caseDir
    try{
        & node "$project/native/compat/probe.mjs" 2>&1 | Set-Content -LiteralPath 'probe.log' -Encoding utf8
        $rc=$LASTEXITCODE
        if($rc -ne 0 -or (Get-Content -LiteralPath 'probe.log' -Raw) -notmatch '(?m)^returned Some\(0\)\r?$'){
            throw "ATC case $op failed (exit $rc). See $caseDir/probe.log"
        }
        if($op -ne 5){
            $bytes=[IO.File]::ReadAllBytes("$caseDir/frame-1.rgba")
            if($bytes.Length -ne 128){throw "ATC case $op unexpected readback size"}
            $alpha=switch($op){2{136}3{192}9{136}10{192}default{255}}
            for($p=0;$p -lt 32;$p++){
                $expected=if(($p%8)-lt 4){@(255,0,0,$alpha)}else{@(0,0,255,255)}
                for($channel=0;$channel -lt 4;$channel++){
                    if($bytes[4*$p+$channel] -ne $expected[$channel]){
                        throw "ATC case $op pixel $p channel $channel mismatch. See $caseDir"
                    }
                }
            }
        }
        "PASS ATC case $op"
    }finally{Pop-Location}
}
