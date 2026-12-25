#requires -Version 7.0
# Use in a separate pwsh process. Only locally compiled synthetic guests run.
param([switch]$Graphics,[switch]$Warp)
if($Warp){$Graphics=$true;$env:RD_WARP='1'}
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Push-Location "$PSScriptRoot/../.."
try{
    . ./env.ps1
    $rel='out/compat-'+[guid]::NewGuid().ToString('N')
    $d=(New-Item -ItemType Directory $rel).FullName
    Write-Output $d
    $env:TEMP=$env:TMP=$d
    $bin="$pwd/.tools/llvm-mingw-20261215-ucrt-x86_64/bin"
    $env:PATH="$bin;$env:PATH"
    $env:RD_COMPAT_GLES=if($Graphics){'1'}else{'0'}
    node native/compat/prepare.mjs $rel
    node tests/native/compat/jni.mjs
    node tests/native/compat/entry.mjs
    node tests/native/compat/build-strings.mjs
    & ./tests/native/compat/dex.ps1 -OutDir $d
    $env:TEMP=$env:TMP=$d
    $src="$d/stage/out/rd-lab/src/lib.rs"
    $rust='.tools/rust/bin/rustc.exe'
    . ./native/compat/inflate.ps1
    Initialize-InflateSources
    $desktopDeps=Build-InflateLibrary x86_64-pc-windows-gnu
    $androidDeps=Build-InflateLibrary aarch64-linux-android
    $wasmDeps=Build-InflateLibrary wasm32-unknown-unknown
    & $rust --edition=2021 @wasmDeps --target wasm32-unknown-unknown --crate-type=cdylib --cfg compat_probe -C panic=abort -C opt-level=2 -C link-arg=--max-memory=1073741824 $src -o "$d/probe.wasm"
    # Compare emulated d2iz with the NDK ARM implementation on the same inputs.
    # Keep its EABI alias local so the test guest still imports __aeabi_d2iz.
    $builtins=& "$llvm/clang.exe" --target=armv7a-linux-androideabi21 -print-libgcc-file-name
    Push-Location $d
    try{
        & "$llvm/llvm-ar.exe" x $builtins fixdfsi.c.o
        & "$llvm/llvm-objcopy.exe" --localize-symbol=__aeabi_d2iz fixdfsi.c.o reference.o
    }finally{Pop-Location}
    foreach($mode in 'arm','thumb','missing','oversize'){
        $opts=switch($mode){'thumb'{'-mthumb'} 'missing'{'-DMISSING'} 'oversize'{'-DOVERSIZE'} default{'-marm'}}
        & "$llvm/clang.exe" --target=armv7a-linux-androideabi21 -shared -fPIC -nostdlib -fno-builtin -O1 '-Wl,--hash-style=sysv' '-Wl,--pack-dyn-relocs=none' '-Wl,--unresolved-symbols=ignore-all' $opts tests/native/compat/guest.c tests/native/compat/bionic.c tests/native/compat/posix_probe.c "$d/reference.o" -o "$d/$mode.so"
    }
    $guestFlags=@('--target=armv7a-linux-androideabi21','-shared','-fPIC','-nostdlib','-fno-builtin','-O1',
        '-Wl,--hash-style=sysv','-Wl,--pack-dyn-relocs=none','-Wl,--unresolved-symbols=ignore-all')
    & "$llvm/clang.exe" @guestFlags -marm '-Wl,-soname,libpeer.so' tests/native/compat/peer.c -o "$d/libpeer.so"
    & "$llvm/clang.exe" @guestFlags -marm '-Wl,-soname,libsaveprobe.so' tests/native/compat/save_probe.c -o "$d/libsaveprobe.so"
    node tests/native/compat/probe-saves.mjs $d
    $extraFlags=@()
    $graphicsLink=@()
    $draw=@()
    if($Graphics){
        $angle=Get-ChildItem "$env:LOCALAPPDATA/Programs/Microsoft VS Code/*/libEGL.dll" |
            Where-Object { Test-Path "$($_.DirectoryName)/libGLESv2.dll" } |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty DirectoryName
        if(!$angle){throw 'Missing desktop ANGLE libraries'}
        & "$bin/clang++.exe" -O2 -std=c++20 -static -Iout/rd-preview/include native/compat/probe-gles.cpp out/rd-preview/libEGL.a out/rd-preview/libGLESv2.a -o "$d/probe-gles.exe"
        $env:PATH="$bin;$angle;$env:PATH"
        node tests/native/compat/probe-gles.mjs "$d/probe-gles.exe" | Tee-Object "$d/probe-gles.txt"
        & "$llvm/clang.exe" @guestFlags -marm '-Wl,-soname,libbuffer.so' tests/native/compat/buffer_probe.c -o "$d/bufferprobe.so"
        node tests/native/compat/buffer-probe.mjs $d $angle | Tee-Object "$d/buffer-probe.txt"
        & "$llvm/clang.exe" @guestFlags -marm '-Wl,-soname,libreadcase.so' tests/native/compat/read_pixels.c tests/native/compat/copy_texture.c -o "$d/readpixels.so"
        node tests/native/compat/read-pixels.mjs $d $angle | Tee-Object "$d/read-pixels.txt"
        & "$llvm/clang.exe" @guestFlags -marm '-Wl,-soname,libshadercase.so' tests/native/compat/shader_queries.c -o "$d/shaderqueries.so"
        node tests/native/compat/shader-queries.mjs $d $angle | Tee-Object "$d/shader-queries.txt"
        & "$llvm/clang.exe" @guestFlags -marm '-Wl,-soname,libatc.so' tests/native/compat/atc.c -o "$d/atc.so"
        # The runner's graphics settings are local to its process.
        pwsh -NoProfile -File tests/native/compat/atc.ps1 -Core $d | Tee-Object "$d/atc.txt"
        & "$llvm/clang.exe" @guestFlags -marm '-Wl,-soname,libdisplayprobe.so' tests/native/compat/display_probe.c -o "$d/displayprobe.so"
        node tests/native/compat/display-probe.mjs $d $angle | Tee-Object "$d/display-probe.txt"
        $extraFlags=@('--cfg','compat_gles')
        $draw=@('-DDRAW')
        # --mount / --group must work from an ordinary shell without ANGLE on PATH.
        $graphicsLink=@('-std=c++20','-O2',"-I$d",'-Inative/preview','-Iout/rd-preview/include',
            'native/compat/pbuffer.cpp','out/rd-preview/libEGL.a','out/rd-preview/libGLESv2.a',
            '-Wl,--delayload=libEGL.dll','-Wl,--delayload=libGLESv2.dll','-ldelayimp')
    }
    foreach($mode in 'arm','thumb'){
        & "$llvm/clang.exe" @guestFlags "-m$mode" @draw '-Wl,-soname,libsurface.so' tests/native/compat/surface.c -o "$d/surface-$mode.so"
    }
    foreach($client in 'client','wrong'){
        $define=if($client -eq 'wrong'){'-DWRONG_VERSION'}else{'-DCLIENT'}
        & "$llvm/clang.exe" @guestFlags -mthumb "-Wl,-soname,lib$client.so" $define tests/native/compat/client.c "$d/libpeer.so" -o "$d/lib$client.so"
    }
    $flags=@('--edition=2021','--crate-name','rdcompat','-C','panic=abort','-C','opt-level=1')
    & $rust @flags @desktopDeps --target x86_64-pc-windows-gnu --crate-type=staticlib --cfg compat_test @extraFlags $src -o "$d/compat.a"
    $libs=@('src/dynarmic/libdynarmic.a','externals/mcl/src/libmcl.a','externals/fmt/libfmt.a','externals/zydis/libZydis.a','externals/zydis/zycore/libZycore.a')|ForEach-Object{"out/dyn-host/$_"}
    'extern "C" void compat_smoke(); extern "C" int link_only(); int main(int argc,char**){if(argc>1)return link_only();compat_smoke();}'|Set-Content "$d/main.cpp" -Encoding ascii
    $dyn='.tools/reference/dynarmic'
    & "$bin/clang++.exe" -std=c++20 -O3 -fvisibility=hidden "-I$dyn/src" "-I$dyn/externals/mcl/include" -Inative/rd -c "$d/stage/out/rd-lab/src/compat_cpu.cpp" -o "$d/compat_cpu.o"
    & "$bin/clang++.exe" -static "$d/main.cpp" "$d/compat.a" "$d/compat_cpu.o" @libs @graphicsLink -luser32 -lws2_32 -luserenv -lbcrypt -lntdll -ldbghelp -lsynchronization -o "$d/smoke.exe"
    javac -d $d native/compat/AmzCheck.java tests/native/compat/AmzSmoke.java tests/native/compat/AmzRanges.java tests/native/compat/FramePng.java
    Push-Location $d
    try {
        java -cp . AmzSmoke | Tee-Object archive-smoke.txt
        & ./smoke.exe | Tee-Object smoke.txt
        & ./smoke.exe --amz roundtrip.amz large plain empty libprobe.so | Tee-Object sample-ranges.txt
        java -cp . AmzRanges roundtrip.amz sample-ranges.txt
        if($Graphics){
            $captures=@(Get-ChildItem -Path 'activity-*/first.rgba' -File)
            if($captures.Count -ne 1){throw 'Missing or duplicate first frame'}
            java -cp . FramePng $captures[0].FullName first.png
            if($Warp -and !(Select-String -Path smoke.txt -Pattern 'renderer=.*(Basic Render|WARP)')){
                throw 'Software renderer was requested but not confirmed'
            }
        }
        & ./smoke.exe --group libclient.so libpeer.so | Tee-Object bundle-link.txt
    } finally { Pop-Location }
    foreach($mode in 'arm','thumb','missing','oversize'){
        node native/compat/elf.mjs "$llvm/llvm-readelf.exe" "$d/$mode.so" $d "$d/$mode.json"
        $report=Get-Content "$d/$mode.json" -Raw | ConvertFrom-Json
        if($mode -in 'arm','thumb'){
            & "$d/smoke.exe" "$d/$mode.so" | Tee-Object "$d/$mode-link.txt"
            $expectedLink="PASS link-only imports=$($report.imported.Count) JNI=$($report.jni.Count) end=$($report.endExclusive) constructors=0 executed=0"
            if((Get-Content "$d/$mode-link.txt" -Raw).Trim() -cne $expectedLink){throw "Link-only mismatch: $mode"}
        }
        $expected=switch($mode){'missing'{'unregistered imports'} 'oversize'{'PT_LOAD overlaps HLE'} default{''}}
        if(($report.blockers -join ',') -ne $expected -or
           ($mode -eq 'missing' -and ($report.missing.name -join ',') -ne 'absent_import') -or
           (!$expected -and ($report.oldOverlap -le 0 -or $report.gl -cnotcontains 'glFlush'))){
            throw "Static and runtime checks disagree for $mode. See $d/$mode.json"
        }
    }
    'PASS static ARM/Thumb, absent import and oversized ELF match runtime results'
    & $rust @flags @androidDeps --target aarch64-linux-android --crate-type=rlib $src -o "$d/librdcompat.rlib"
    'PASS Android ARM64 Rust library compiled'
}finally{Pop-Location}
