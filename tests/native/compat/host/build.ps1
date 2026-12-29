#requires -Version 7.3
# Run in a fresh pwsh. Only synthetic guests are linked.
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Push-Location "$PSScriptRoot/../../../.."
try {
    . ./env.ps1
    $rel='out/compat-'+[guid]::NewGuid().ToString('N')
    $d=(New-Item -ItemType Directory $rel).FullName
    Write-Output $d
    $env:TEMP=$env:TMP=$d
    & ./native/compat/host/prepare.ps1 $rel
    $src="$d/stage/out/rd-lab/src"
    $hostSrc="$PWD/native/compat/host"
    Add-Content "$src/lib.rs" 'mod art_smoke;'
    Copy-Item "$PSScriptRoot/art_smoke.rs" $src
    foreach($mode in 'arm','thumb'){
        & "$llvm/clang.exe" --target=armv7a-linux-androideabi21 -shared -fPIC -nostdlib -fno-builtin -O1 "-m$mode" `
            '-Wl,--hash-style=sysv' '-Wl,--pack-dyn-relocs=none' '-Wl,-soname,libartguest.so' `
            "$PSScriptRoot/guest.c" -o "$src/guest-$mode.so"
    }
    $bin="$PWD/.tools/llvm-mingw-20261215-ucrt-x86_64/bin"
    $jdk=Split-Path -Parent (Split-Path -Parent (Get-Command javac).Source)
    . ./native/compat/inflate.ps1
    Initialize-InflateSources
    function Invoke-ArtRust {
        & "$PWD/.tools/rust/bin/rustc.exe" @sysOpts @args
        if($LASTEXITCODE){throw "rustc failed ($LASTEXITCODE)"}
    }
    $rust='Invoke-ArtRust'
    $env:PATH="$bin;$env:PATH"
    foreach($target in 'x86_64-pc-windows-gnu','aarch64-linux-android'){
        $sysOpts=@()
        Write-Output "Building $target"
        $deps=Build-InflateLibrary $target
        $archive="$d/$target/bridge.a"
        $jitCfg=@()
        $jitLink=@()
        if($target -eq 'aarch64-linux-android'){
            & ./native/rd/fast-imports.ps1 -Stage $src -Profile Portable
            $jitCfg=@('--cfg','art_jit','--cfg','art_loader','--cfg','rd_short_compare')
            $dyn='.tools/reference/dynarmic'
            node native/compat/arm64-cache.mjs $d
            if($LASTEXITCODE){throw 'ARM64 cache adapter failed'}
            $cacheOpts=@('-DDYNARMIC_ENABLE_CPU_FEATURE_DETECTION=1','-DDYNARMIC_ENABLE_NO_EXECUTE_SUPPORT=1',
                '-DFMT_USE_USER_DEFINED_LITERALS=1','-DNDEBUG','-fbracket-depth=1024')
            & "$llvm/clang++.exe" --target=aarch64-linux-android29 -std=c++20 -O3 -fPIC -fvisibility=hidden @cacheOpts `
                "-I$dyn/src" "-I$dyn/externals/mcl/include" "-I$dyn/externals/oaknut/include" "-I$dyn/externals/fmt/include" `
                "-I$dyn/externals/robin-map/include" -isystem .tools/boost_1_86_0 -c "$d/address_space.cpp" -o "$d/address_space.o"
            if($LASTEXITCODE){throw 'ARM64 cache build failed'}
            $jitLink=@("$d/compat_cpu.o","$d/address_space.o")
            foreach($lib in 'src/dynarmic/libdynarmic.a','externals/mcl/src/libmcl.a','externals/fmt/libfmt.a'){
                $jitLink+=(Resolve-Path "out/dynarmic-arm64/$lib" -ErrorAction Stop).Path
            }
            & "$llvm/clang++.exe" --target=aarch64-linux-android29 -std=c++20 -O3 -fPIC -fvisibility=hidden `
                -DRD_SHORT_COMPARE -DRD_ARM64_BANKS "-I$dyn/src" "-I$dyn/externals/mcl/include" -Inative/rd -c "$src/compat_cpu.cpp" -o "$d/compat_cpu.o"
            if($LASTEXITCODE){throw 'ARM64 Dynarmic bridge failed'}
        }
        Invoke-ArtRust --edition=2021 @jitCfg --crate-name rdart --crate-type staticlib -C panic=abort -C opt-level=1 `
            --target $target @deps "$src/lib.rs" -o $archive
        if($target -like '*windows*'){
            & "$bin/clang++.exe" -std=c++20 -static -shared "-I$jdk/include" "-I$jdk/include/win32" `
                "$PSScriptRoot/jni.cpp" $archive -luser32 -lws2_32 -luserenv -lbcrypt -lntdll -ldbghelp -lsynchronization -o "$d/art_smoke.dll"
        }else{
            $dest=(New-Item -Type Directory "$d/lib/arm64-v8a").FullName
            $glesFlags=@()
            if($env:RD_GLES_STATS -eq '1'){$glesFlags+='-DRD_GLES_STATS'}
            & "$llvm/clang++.exe" "--target=${target}29" @glesFlags -std=c++20 -shared -fPIC -O2 '-Wl,-z,max-page-size=16384' `
                '-Wl,--exclude-libs,ALL' '-Wl,--no-undefined' -static-libstdc++ -s "-I$d" "-I$PWD/native/preview" `
                "$PSScriptRoot/jni.cpp" "$hostSrc/gles.cpp" "$hostSrc/audio.cpp" $archive @jitLink `
                -llog -ldl -lm -landroid -laaudio -lEGL -lGLESv2 -o "$dest/libart_smoke.so"
            $lib="$dest/libart_smoke.so"
            $elf=& "$llvm/llvm-readelf.exe" --wide -h -l $lib
            $segments=@($elf -match '^\s*LOAD\s')
            if(!($elf -match 'Machine:\s+AArch64') -or !$segments.Count -or ($segments -notmatch '\s0x4000\s*$')){
                throw 'Expected AArch64 with 16 KiB LOAD alignment'
            }
            $symbols=& "$llvm/llvm-nm.exe" -D --defined-only $lib
            if(!($symbols -match ' T Java_local_retrodroid_artprobe_Bridge_bind$')){throw 'JNI binding missing'}
            Write-Output "PASS AArch64 JNI export and 16 KiB alignment ($($segments.Count) segments)"
        }
    }
    $work=$d
    $null=New-Item -Type Directory "$work/payload","$work/desktop"
    javac --release 17 -d "$work/payload" "$PSScriptRoot/Payload.java"
    jar --create --file "$work/payload.jar" -C "$work/payload" .
    javac --release 17 -d "$work/desktop" "$PSScriptRoot/Bridge.java" "$PSScriptRoot/Desktop.java"
    java --enable-native-access=ALL-UNNAMED -Xcheck:jni "-Djava.library.path=$d" -cp "$work/desktop" local.retrodroid.artprobe.Desktop "$work/payload.jar"
    # Map Rust's GNU link names to the matching LLVM-MinGW runtimes in this build directory only.
    $builtins=& "$bin/clang.exe" -print-libgcc-file-name
    Copy-Item $builtins "$d/libgcc.a"
    Copy-Item "$bin/../x86_64-w64-mingw32/lib/libunwind.a" "$d/libgcc_eh.a"
    Invoke-ArtRust --edition=2021 --target x86_64-pc-windows-gnu -L "native=$d" --test native/compat/art_warm.rs -o "$d/warm.exe"
    & "$d/warm.exe"
    $headers=(New-Item -Type Directory "$d/include").FullName
    foreach($header in 'GLES2','KHR'){
        Copy-Item "$llvm/../sysroot/usr/include/$header" $headers -Recurse
    }
    foreach($test in 'GlesBackend','AudioPacing','StaticVertexBuffers','DisplayPass','ScreenQuad'){
        & "$bin/clang++.exe" -std=c++20 -static "-I$hostSrc" "-I$headers" `
            "$PSScriptRoot/${test}Test.cpp" -o "$d/$test.exe"
        & "$d/$test.exe"
        Write-Output "PASS $test"
    }
    $javaSources=(Get-ChildItem "$hostSrc/*.java","$PSScriptRoot/*Test.java").FullName
    javac --release 17 -classpath $androidJar -d "$work/desktop" @javaSources
    foreach($test in 'LayoutTest','FramePacerTest','SurfacePausePairingTest','HostStateTest','HostFilesTest'){
        java -cp "$work/desktop" "local.retrodroid.host.$test"
        Write-Output "PASS $test"
    }
} finally {Pop-Location}
