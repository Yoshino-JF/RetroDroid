# Modify only a fresh staging copy. The caller supplies its game policy.
param([Parameter(Mandatory)][string]$Stage,
      [ValidateSet('Portable','Extended','Memory')][string]$Profile='Portable',
      [switch]$CpuOnly,[switch]$BridgeOnly)
$ErrorActionPreference='Stop'
if($CpuOnly -and $BridgeOnly){throw 'Select at least one side of the bridge'}
$dir=(Resolve-Path -LiteralPath $Stage).Path
if($dir -notmatch '[/\\]out[/\\](compat|cache-lab)-[0-9a-f]{32}[/\\]'){throw 'Expected a private build stage'}
function Replace-RdMarker([string]$Text,[string]$Before,[string]$After){
    $first=$Text.IndexOf($Before,[StringComparison]::Ordinal)
    if($first -lt 0 -or $first -ne $Text.LastIndexOf($Before,[StringComparison]::Ordinal)){
        throw "Incompatible CPU bridge at $Before"
    }
    return $Text.Replace($Before,$After)
}
$predicate=switch($Profile){
    Memory   {'(21..=23).contains(&n)'}
    Portable {'crate::fast_imports::allowed(n,false)'}
    Extended {'crate::fast_imports::allowed(n,true)'}
}
if(!$CpuOnly){
    $bridge=[IO.File]::ReadAllText("$dir/bridge.rs")
    $bridge=Replace-RdMarker $bridge '"strncasecmp"=>4,_=>continue,' @"
"strncasecmp"=>4,name=>match crate::fast_imports::slot(name){
                    Some(n) if $predicate=>n,_=>continue
                },
"@
    if(Test-Path "$dir/fast_imports.rs"){throw 'Fast imports already staged'}
}
if(!$BridgeOnly){
    $cpu=[IO.File]::ReadAllText("$dir/compat_cpu.cpp")
    $cpu=Replace-RdMarker $cpu '#include "cpu.h"' @'
#include "cpu.h"
extern "C" bool rd_fast_memory(uint8_t*,uint32_t,uint32_t,uint32_t,uint32_t,uint32_t);
extern "C" uint32_t rd_fast_scalar(uint32_t,uint32_t,uint32_t);
extern "C" uint64_t rd_fast_double(uint32_t,uint32_t,uint32_t,uint32_t,uint32_t);
'@
    $limit=switch($Profile){
        Memory {'(kind>4 && (kind<21 || kind>23))'}
        Portable {'(kind==16 || kind==17 || kind>23)'}
        Extended {'kind>32'}
    }
    $cpu=Replace-RdMarker $cpu 'kind<1 || kind>4' "kind<1 || $limit"
    # Preserve caller, tick, ARM/Thumb and IT-state guards.
    $cpu=Replace-RdMarker $cpu 'const bool fold=kind>=3;' @'
if(kind>=5){
            if(kind>=21 && kind<=23){
                if(!rd_fast_memory(memory,size,kind,r[0],r[1],r[2]))return false;
                /* rd-memory-hit */
            }else{
                /* rd-before-scalar */
                if(kind<=18 || kind==24 || kind==32){
                    r[0]=rd_fast_scalar(kind,r[0],r[1]);
                }else{
                    const uint64_t value=rd_fast_double(kind,r[0],r[1],r[2],r[3]);
                    r[0]=uint32_t(value);
                    r[1]=uint32_t(value>>32);
                }
            }
            r[15]=dest;
            jit->SetCpsr((flags&~32u)|((lr&1)<<5));
            return true;
        }
        const bool fold=kind>=3;
'@
}
if(!$CpuOnly){
    Copy-Item -LiteralPath "$PSScriptRoot/fast_imports.rs" -Destination "$dir/fast_imports.rs"
    Add-Content -LiteralPath "$dir/lib.rs" -Value ([Environment]::NewLine+'mod fast_imports;')
    [IO.File]::WriteAllText("$dir/bridge.rs",$bridge)
}
if(!$BridgeOnly){[IO.File]::WriteAllText("$dir/compat_cpu.cpp",$cpu)}
