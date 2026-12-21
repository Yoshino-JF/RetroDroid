#requires -Version 7.0
param([Parameter(Mandatory)][string]$Archive,[Parameter(Mandatory)][string]$Library,[Parameter(Mandatory)][string]$Core)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$path=(Resolve-Path -LiteralPath $Archive).Path
$corePath=(Resolve-Path -LiteralPath $Core).Path
Push-Location "$PSScriptRoot/../.."
try{
    . ./env.ps1
    $d=(New-Item -ItemType Directory -Path ('out/inspect-data-'+[guid]::NewGuid().ToString('N'))).FullName
    Write-Output $d
    $env:TEMP=$env:TMP=$d
    java native/compat/AmzCheck.java $path $Library "$d/guest.so" | Tee-Object "$d/entries.txt"
    node native/compat/elf.mjs "$llvm/llvm-readelf.exe" "$d/guest.so" $corePath "$d/guest.json"
    Get-FileHash -LiteralPath $path,"$d/guest.so" | Select-Object Path,Hash | ConvertTo-Json | Set-Content "$d/inputs.json"
    $e=Get-Content "$d/guest.json" -Raw | ConvertFrom-Json
    "$Library imports=$($e.imported.Count) missing=$($e.missing.Count) JNI=$($e.jni.Count) GL=$($e.gl.Count) oldOverlap=$($e.oldOverlap) headroom=$($e.headroom) blockers=$($e.blockers -join ',')"
}finally{Pop-Location}
