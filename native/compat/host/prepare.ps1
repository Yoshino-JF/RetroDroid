# Run from the repository root with a fresh relative output directory.
param([Parameter(Mandatory)][string]$rel)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$d=(Resolve-Path -LiteralPath $rel).Path
$oldGles=$env:RD_COMPAT_GLES
try {
    $env:RD_COMPAT_GLES='1'
    node native/compat/prepare.mjs $rel
} finally {
    $env:RD_COMPAT_GLES=$oldGles
}
$src="$d/stage/out/rd-lab/src"
$main=Get-Content -Raw "$src/lib.rs"
$stub='#[cfg(compat_probe)] mod bridge {'
$live='#[cfg(not(compat_probe))] mod bridge;'
if(!$main.Contains($stub) -or !$main.Contains($live)){throw 'Interpreter module changed'}
$hostSrc=$PSScriptRoot
$main.Replace($live,'#[cfg(art_jit)] mod bridge;').Replace($stub,'#[cfg(not(art_jit))] mod bridge {') + "`n#[cfg(art_loader)] mod art_loader;" | Set-Content "$src/lib.rs"
Copy-Item "$hostSrc/art_loader.rs","native/compat/art_warm.rs" $src
$glHeader=Get-Content "$d/staged_gl.h" -Raw
if(!$glHeader.Contains('ensure(p && p<capacity')){throw 'Unexpected MC2 pointer validation'}
$guard='for(auto& v:attribs)ensure(!v.enabled || !v.client,"mixed index buffers");'
if($glHeader.Split([string[]]@($guard),[StringSplitOptions]::None).Count -ne 2){throw 'Unexpected MC2 index validation'}
$glHeader=$glHeader.Replace($guard,'for(auto& v:attribs)if(v.enabled && v.client){checkArrays(artIndexLimit(element,a[3],n,typeWidth(a[2])));break;}')
$glHeader.Replace('ensure(p && p<capacity','ensure(p>=0x100000 && p<capacity') | Set-Content "$d/staged_gl.h"
