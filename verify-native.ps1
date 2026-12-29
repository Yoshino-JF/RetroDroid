#requires -Version 7.0
# Dynarmic proof of concept. No change to the signed runner or phone.
param([switch]$Setup,[switch]$Build)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$previousPath=$env:PATH
Push-Location $PSScriptRoot
try {
. .\env.ps1
$null=New-Item -ItemType Directory -Force .tools/tmp,out
$pin=$rdTools.dynarmic
$src='.tools/reference/dynarmic'
$hostbin="$pwd\.tools\llvm-mingw-20261215-ucrt-x86_64\bin"
if($Setup){
    $null=New-Item -ItemType Directory -Force .tools/downloads,.tools/reference,out
    if(!(Test-Path $src)){
        git init -q $src
        git -C $src fetch --depth 1 https://github.com/Vita3K/dynarmic.git $pin
        git -C $src checkout -q --detach FETCH_HEAD
    }
    if(!(Test-Path "$hostbin\clang++.exe")){
        $zip='llvm-mingw-20261215-ucrt-x86_64.zip'
        curl.exe -sSfL --retry 2 --max-time 250 -o ".tools/downloads/$zip" "https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/$zip"
        if((Get-FileHash ".tools/downloads/$zip").Hash -ne '3a8a99a53ba23f48e8f9c41214e3170a97aeb1b0b7d9dd2eb4e2c514669a2797'){throw 'SHA256'}
        tar.exe -xf ".tools/downloads/$zip" -C .tools; .tools/llvm-mingw-20261215-ucrt-x86_64/bin/clang.exe --version
    }
    if(!(Test-Path .tools/boost_1_86_0/boost/version.hpp)){
        $zip='boost_1_86_0.tar.bz2'
        curl.exe -fsSL --retry 2 --max-time 250 -o ".tools/downloads/$zip" "https://archives.boost.io/release/1.86.0/source/$zip"
        if((Get-FileHash ".tools/downloads/$zip").Hash -ne '1bed88e40401b2cb7a1f76d4bab499e352fa4d0c5f31c0dbae64e24d34d7513b'){throw 'SHA256'}
        tar.exe -xf ".tools/downloads/$zip" -C .tools boost_1_86_0/boost; Test-Path .tools/boost_1_86_0/boost/version.hpp
    }
    if(!(Test-Path .tools/reference/mc2-runtime)){
        $ref='.tools/reference/mc2-runtime'
        git init -q $ref
        git -C $ref fetch --depth 1 https://github.com/aryanbaburajan/modern-combat-2.git $rdTools.runtime
        git -C $ref checkout -q --detach FETCH_HEAD
    }
    $Build=$true
}
if((git -C $src rev-parse HEAD) -ne $pin -or (git -C $src status --porcelain)){throw 'Unexpected Dynarmic source'}
$runtime='.tools/reference/mc2-runtime'
if((git -C $runtime rev-parse HEAD) -ne $rdTools.runtime -or (git -C $runtime status --porcelain -- engine)){throw 'Unexpected interpreter version'}
if($Build){
# NDK first. Keep the Android compiler ahead of the host compiler.
cmake -S .tools/reference/dynarmic -B out/dynarmic-arm64 -G Ninja "-DCMAKE_TOOLCHAIN_FILE=$env:ANDROID_NDK_HOME\build\cmake\android.toolchain.cmake" "-DBoost_INCLUDE_DIR=$pwd\.tools\boost_1_86_0" -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-29 -DCMAKE_BUILD_TYPE=Release -DDYNARMIC_FRONTENDS=A32 -DDYNARMIC_USE_BUNDLED_EXTERNALS=ON -DDYNARMIC_TESTS=OFF -DDYNARMIC_WARNINGS_AS_ERRORS=OFF -DDYNARMIC_ENABLE_NO_EXECUTE_SUPPORT=ON -DCMAKE_POSITION_INDEPENDENT_CODE=ON *> .tools/tmp/dyn-config.log
cmake --build out/dynarmic-arm64 --target dynarmic -j 8 *> .tools/tmp/dyn-build.log; Get-Content .tools/tmp/dyn-build.log -Tail 2
# Only the desktop copy needs the libc++ and x64 fixes. Keep W^X enabled.
git -C .tools/reference/dynarmic archive --format=tar -o "$pwd\.tools\tmp\dyn-src.tar" HEAD
$null=New-Item -ItemType Directory -Force out/dyn-src
tar.exe -xf .tools/tmp/dyn-src.tar -C out/dyn-src
$fmt="$pwd\out\dyn-src\externals\fmt\include\fmt\ostream.h"
$old=[IO.File]::ReadAllText($fmt)
if(([regex]::Matches($old,'#elif defined\(_WIN32\) && defined\(_LIBCPP_VERSION\)')).Count -ne 3){throw 'unexpected fmt version'}
[IO.File]::WriteAllText($fmt,$old.Replace('#elif defined(_WIN32) && defined(_LIBCPP_VERSION)','#elif 0 // private libc++ stream header removed'))
$emit="$pwd\out\dyn-src\src\dynarmic\backend\x64\a32_emit_x64.cpp"
$old=[IO.File]::ReadAllText($emit).Replace("`r`n","`n")
if(!$old.Contains('    code.PreludeComplete();') -or !$old.Contains("return FastmemCallback(rip_);"+[char]10+'    });')){throw 'unexpected x64 prelude'}
[IO.File]::WriteAllText($emit,$old.Replace('    code.PreludeComplete();','').Replace("return FastmemCallback(rip_);"+[char]10+'    });',"return FastmemCallback(rip_);"+[char]10+'    });'+[char]10+'    code.PreludeComplete();'))
$iface="$pwd\out\dyn-src\src\dynarmic\backend\x64\a32_interface.cpp"
$old=[IO.File]::ReadAllText($iface)
if(!$old.Contains('return this_.GetCurrentBlock();')){throw 'unexpected JIT thunk'}
[IO.File]::WriteAllText($iface,"#include <xmmintrin.h>"+[char]10+$old.Replace('return this_.GetCurrentBlock();',@'
const auto guest_mxcsr = _mm_getcsr();
        const auto ptr = this_.GetCurrentBlock();
        _mm_setcsr(guest_mxcsr);
        return ptr;
'@))
$env:PATH="$pwd\.tools\llvm-mingw-20261215-ucrt-x86_64\bin;$env:PATH"
cmake -S out/dyn-src -B out/dyn-host -G Ninja "-DCMAKE_CXX_FLAGS=-include vector -include array -include cstdint -include algorithm -include string -include limits" -DCMAKE_C_COMPILER=clang -DCMAKE_CXX_COMPILER=clang++ "-DBoost_INCLUDE_DIR=$pwd\.tools\boost_1_86_0" -DCMAKE_BUILD_TYPE=Release -DDYNARMIC_FRONTENDS=A32 -DDYNARMIC_USE_BUNDLED_EXTERNALS=ON -DDYNARMIC_TESTS=OFF -DDYNARMIC_WARNINGS_AS_ERRORS=OFF -DDYNARMIC_ENABLE_NO_EXECUTE_SUPPORT=ON *> .tools/tmp/dyn-host-config.log
cmake --build out/dyn-host --target dynarmic -j 6 *> .tools/tmp/dyn-host-build.log; Get-Content .tools/tmp/dyn-host-build.log -Tail 2
}
$env:PATH="$hostbin;$env:PATH"
$src='.tools/reference/dynarmic'
$opts=@('-std=c++20','-O3',"-I$src/src","-I$src/externals/mcl/include",'-Inative/rd','-fvisibility=hidden')
$lib=@('src/dynarmic/libdynarmic.a','externals/mcl/src/libmcl.a','externals/fmt/libfmt.a')
$a=$lib | ForEach-Object {"out/dynarmic-arm64/$_"}
$h=($lib+@('externals/zydis/libZydis.a','externals/zydis/zycore/libZycore.a')) | ForEach-Object {"out/dyn-host/$_"}
$arm=@('--target=aarch64-linux-android29','-Wl,-z,max-page-size=16384','-Wl,--exclude-libs,ALL','-Wl,--no-undefined','-static-libstdc++')
& "$llvm\clang++.exe" @opts @arm -fPIC -shared '-Wl,-soname,libretro_cpu.so' native/rd/cpu.cpp @a -llog -o out/dynarmic-arm64/libretro_cpu.so
& "$hostbin\clang++.exe" @opts -c native/rd/cpu.cpp -o out/dyn-host/rd.o
& "$hostbin\clang++.exe" @opts -static tests/native/replay.cpp tests/native/session.cpp out/dyn-host/rd.o @h -o out/dyn-host/replay.exe
& "$llvm\clang++.exe" @opts @arm tests/native/replay.cpp tests/native/session.cpp -Lout/dynarmic-arm64 -lretro_cpu '-Wl,-rpath,$ORIGIN' -o out/dynarmic-arm64/rd-replay
foreach($file in @('libretro_cpu.so','rd-replay')){
    $path="out/dynarmic-arm64/$file"
    & "$llvm\llvm-objcopy.exe" --only-keep-debug $path "$path.dbg"
    & "$llvm\llvm-strip.exe" --strip-unneeded $path
    $elf=& "$llvm\llvm-readelf.exe" -h -l -d $path
    $loads=@($elf | Where-Object {$_ -match '^\s*LOAD\s'})
    if(!($elf -match 'Machine:\s+AArch64') -or !$loads.Count -or ($loads -notmatch '0x4000\s*$') -or ($loads -match 'RWE') -or ($elf -match 'TEXTREL')){throw "Unexpected ELF layout: $file"}
}
$symbols=& "$llvm\llvm-nm.exe" -D --defined-only out/dynarmic-arm64/libretro_cpu.so
if((($symbols | ForEach-Object {($_ -split '\s+')[-1]} | Sort-Object) -join ',') -ne 'rd_create,rd_create_live,rd_destroy,rd_run,rd_ticks'){throw 'Unexpected ABI'}
Write-Host 'PASS ARM64 ELF layout and public ABI'
} finally {
    $env:PATH=$previousPath
    Pop-Location
}
