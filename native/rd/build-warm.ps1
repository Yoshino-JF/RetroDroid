# Build a private replacement object before libdynarmic.a. Keep the reference tree clean.
param([switch]$HostBuild,[string]$Training,[switch]$GlyphProbe,[switch]$CompareProbe,
      [ValidatePattern('^cache-lab-[a-f0-9]{32}$')][string]$CandidateWork,[switch]$ShortCompare,
      [switch]$BoundaryOnly,[ValidatePattern('^compare-live-[a-f0-9]{32}$')][string]$GlyphBench)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Push-Location "$PSScriptRoot/../.."
try {
. ./env.ps1
$ref='.tools/reference/dynarmic'
if((git -C $ref rev-parse HEAD) -ne 'e6fc9c5d8e6bad0572fd916a734d144d5048258c' -or
   (git -C $ref status --porcelain)){throw 'Unexpected CPU backend revision'}
if((Get-FileHash out/rd-lab/game.so).Hash -ne 'A3A29A431EDCB77400CB97C5024F2CC4773714279C47351C299E0A4249AB920C'){throw 'Unexpected guest build'}
$arch=if($HostBuild){'x64'}else{'arm64'}
$work="out/rd-warm/$arch"
if($GlyphBench -and !$GlyphProbe){throw 'GlyphBench requires GlyphProbe'}
if($ShortCompare -and !$CandidateWork){throw 'ShortCompare requires private candidate output'}
if($BoundaryOnly -and (!$CandidateWork -or $ShortCompare)){throw 'BoundaryOnly requires an isolated fallback test'}
if($CandidateWork){
    if($HostBuild -or $GlyphProbe -or $CompareProbe){throw 'Candidate requires uninstrumented Android CPU'}
    $work="out/$CandidateWork/cpu"
    if($BoundaryOnly){$work="out/$CandidateWork/cpu-boundary"}
}
if($CompareProbe){
    if($HostBuild -or $GlyphProbe){throw 'Use CompareProbe separately on Android'}
    $work='out/rd-warm/arm64-compare'
}
if($GlyphProbe){
    if($HostBuild -or (Get-FileHash out/rd-preview/sample.bin).Hash -ne '1250B2EC0E146513DC1819B7A3E161425614D77D18C678182B44EE1B5AFF633F'){throw 'Unexpected glyph probe inputs'}
    py -B tests/native/glyph-identity.py
    $work=if($GlyphBench){"out/$GlyphBench/glyph-cpu"}else{'out/rd-warm/arm64-glyph'}
}
$null=New-Item -ItemType Directory -Force $work
if(!$Training){
    $Training=Get-ChildItem 'out/rd-drop-*/cold.keys','out/rd-075/default.keys' -ErrorAction SilentlyContinue |
        Where-Object {(Get-FileHash $_.FullName).Hash -eq 'F96BD7D3B30597535B093144021F65E9AA63FAC913536B35DE2DFC5FE0BB81DC'} |
        Select-Object -First 1 -ExpandProperty FullName
    if(!$Training){throw 'Missing verified trace. Run tests/native/transition.ps1 -JitStudy with the second mission checkpoint.'}
}
py -B native/rd/warm-plan.py $Training "$work/plan.inc"
$src=if($HostBuild){'out/dyn-src'}else{$ref}
$build=if($HostBuild){'out/dyn-host'}else{'out/dynarmic-arm64'}
$code=[IO.File]::ReadAllText((Resolve-Path "$src/src/dynarmic/backend/$arch/a32_interface.cpp"))
function Edit-WarmInterface([string]$from,[string]$to){
    if([regex]::Matches($script:code,[regex]::Escape($from)).Count -ne 1){throw "Unexpected interface marker $from"}
    $script:code=$script:code.Replace($from,$to)
}
Edit-WarmInterface '    HaltReason Run() {' ("#include `"warm-method.inc`"`n    HaltReason Run() {")
$ctor=if($HostBuild){'impl(std::make_unique<Impl>(this, std::move(conf)))'}else{'impl(std::make_unique<Impl>(this, conf))'}
Edit-WarmInterface "$ctor {}" "$ctor { rdwarm::active={impl.get(),&Impl::WarmOne,0}; }"
Edit-WarmInterface 'Jit::~Jit() = default;' 'Jit::~Jit() { if(rdwarm::active.owner==impl.get())rdwarm::active={}; }'
$preamble='#include "warm.h"'+[char]10+'#include "dynarmic/frontend/A32/a32_location_descriptor.h"'+[char]10
[IO.File]::WriteAllText("$pwd/$work/interface.cpp",$preamble+$code)
$rule=Select-String -Path "$build/build.ninja" -Pattern "^build [^ ]*/$arch/a32_interface.cpp.o(bj)?:" -Context 0,5
if(@($rule).Count -ne 1){throw 'Missing backend build rule'}
$lines=$rule.Context.PostContext
$includes=(($lines|Where-Object {$_ -match '^  INCLUDES ='}) -replace '^  INCLUDES = ','') -split ' '
$defines=(($lines|Where-Object {$_ -match '^  DEFINES ='}) -replace '^  DEFINES = ','') -split ' '
if(!$includes -or !$defines){throw 'Missing backend definitions'}
$opts=@('-std=c++20','-O3','-DNDEBUG','-fvisibility=hidden','-fbracket-depth=1024','-Inative/rd',"-I$work")
if($GlyphProbe){$opts+=@('-DRD_GLYPH_PHONE','-Itests/native')}
if($GlyphBench){$opts+='-DRD_GLYPH_BENCH'}
if($CompareProbe){$opts+='-DRD_COMPARE_PROBE'}
if($ShortCompare){$opts+='-DRD_SHORT_COMPARE'}
if($BoundaryOnly){$opts+='-DRD_BOUNDARY_ONLY'}
if($HostBuild){
    $bin='.tools/llvm-mingw-20261215-ucrt-x86_64/bin'
    & "$bin/clang++.exe" @opts @includes @defines -include vector -include array -include algorithm -include string -include limits -c "$work/interface.cpp" -o "$work/interface.o"
    $libs=@('src/dynarmic/libdynarmic.a','externals/mcl/src/libmcl.a','externals/fmt/libfmt.a',
        'externals/zydis/libZydis.a','externals/zydis/zycore/libZycore.a') | ForEach-Object {"$build/$_"}
    & "$bin/clang++.exe" -std=c++20 -O2 -static -Inative/rd "-I$work" tests/native/warm-check.cpp out/dyn-host/rd.o "$work/interface.o" @libs -o "$work/warm-check.exe"
    & "$work/warm-check.exe"
}else{
    $libs=@('src/dynarmic/libdynarmic.a','externals/mcl/src/libmcl.a','externals/fmt/libfmt.a') | ForEach-Object {"$build/$_"}
    $so="$work/libretro_cpu.so"
    & "$llvm/clang++.exe" @opts @includes @defines --target=aarch64-linux-android29 -fPIC -shared -static-libstdc++ '-Wl,-z,max-page-size=16384' '-Wl,--exclude-libs,ALL' '-Wl,--no-undefined' '-Wl,-soname,libretro_cpu.so' native/rd/cpu.cpp "$work/interface.cpp" @libs -llog -o $so
    if($GlyphProbe){Copy-Item $so "$work/glyph-symbols.so" -Force}
    & "$llvm/llvm-strip.exe" --strip-unneeded $so
    $elf=& "$llvm/llvm-readelf.exe" -h -l -d $so
    $loads=@($elf | Where-Object {$_ -match '^\s*LOAD\s'})
    if(!($elf -match 'Machine:\s+AArch64') -or !$loads.Count -or ($loads -notmatch '0x4000\s*$') -or ($loads -match 'RWE') -or ($elf -match 'TEXTREL')){throw 'Unexpected warm ELF layout'}
    $symbols=& "$llvm/llvm-nm.exe" -D --defined-only $so
    $expected='Java_local_retrodroid_lab_LiveMenu_warmSlice,rd_create,rd_create_live,rd_destroy,rd_run,rd_ticks'
    if($CompareProbe){$expected=$expected.Replace(',rd_create,',',rd_bind_compare,rd_compare_count,rd_create,')}
    if($ShortCompare){$expected=$expected.Replace(',rd_create,',',rd_bind_compare,rd_create,')}
    if((($symbols | ForEach-Object {($_ -split '\s+')[-1]} | Sort-Object) -join ',') -ne $expected){throw 'Unexpected warm ABI'}
}
Write-Host "PASS $arch warm interface and pinned plan"
}finally{Pop-Location}
