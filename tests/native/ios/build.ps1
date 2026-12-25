#requires -Version 7.3
# Use a fresh pwsh process. No third-party program or resource input.
param([string]$ToolRoot=(Resolve-Path "$PSScriptRoot/../../..").Path,
      [string]$UnicornPath,[switch]$Warp)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Push-Location "$PSScriptRoot/../../.."
try {
    . "$ToolRoot/env.ps1"
    $out=(New-Item -Type Directory ("out/ios-lab-"+[guid]::NewGuid().ToString("N"))).FullName
    Write-Output $out
    $env:TEMP=$env:TMP=$out
    if(!$UnicornPath){$UnicornPath="$ToolRoot/.tools/arm-test"}
    $env:PYTHONPATH=$UnicornPath
    $env:PYTHONDONTWRITEBYTECODE='1'
    $src=$PSScriptRoot
    & "$llvm/clang.exe" -target arm64-apple-ios12.0 -ffreestanding -fno-stack-protector -fno-vectorize -fno-slp-vectorize -mgeneral-regs-only -O2 -Wall -Wextra -Werror -Inative/ios -c tests/native/ios/fixture.c -o "$out/fixture.o"
    & "$llvm/ld.lld.exe" -flavor darwin -arch arm64 -platform_version ios 12.0 12.0 -e _rd_frame -no_uuid -no_adhoc_codesign -o "$out/fixture" "$out/fixture.o"
    & "$llvm/clang.exe" -target arm64-apple-ios12.0 -ffreestanding -O2 -Wall -Wextra -Werror -c "$src/dependencies.m" -o "$out/meta.o"
    & "$llvm/ld.lld.exe" -flavor darwin -arch arm64 -platform_version ios 12.0 12.0 -undefined dynamic_lookup -e _main -o "$out/meta" "$out/meta.o"
    python "$src/pack_fixture.py" $out
    & "$llvm/clang.exe" -target arm64-apple-ios12.0 -ffreestanding -fno-stack-protector -fno-objc-arc -O2 -Wall -Wextra -Werror -Inative/ios -c "$src/messages.m" -o "$out/messages.o"
    & "$llvm/clang.exe" -target arm64-apple-ios12.0 -ffreestanding -fno-stack-protector -fno-objc-arc -O2 -Wall -Wextra -Werror -Inative/ios -c "$src/methods.m" -o "$out/methods.o"
    & "$llvm/clang.exe" -target arm64-apple-ios12.0 -ffreestanding -fno-stack-protector -fno-objc-arc -O2 -Wall -Wextra -Werror -Inative/ios -Xclang -ast-dump=json -fsyntax-only "$src/messages.m" > "$out/calls.json"
    python "$src/link_messages.py" $out $llvm
    & "$llvm/clang.exe" -target arm64-apple-ios12.0 -ffreestanding -fno-stack-protector -fno-vectorize -fno-slp-vectorize -O2 -Wall -Wextra -Werror -Inative/ios -c "$src/apple_draw.c" -o "$out/apple_draw.o"
    python "$src/link_draw.py" $out $llvm
    # A/B reference only. The native control is never added to the APK.
    $control=(New-Item -Type Directory "$out/control").FullName
    & "$llvm/clang.exe" --target=aarch64-linux-android29 -ffreestanding -fno-stack-protector -fno-vectorize -fno-slp-vectorize -fPIC -O2 -Wall -Wextra -Werror -Inative/ios -c "$src/apple_draw.c" -o "$control/native.o"
    & "$llvm/llvm-objcopy.exe" --dump-section ".text=$control/draw.bin" "$control/native.o" "$control/inspection.o"
    & "$llvm/llvm-objdump.exe" -r "$control/native.o" | Set-Content -Encoding ascii "$control/relocations.txt"
    & "$llvm/clang.exe" --target=aarch64-linux-android29 -shared -s "$control/native.o" -lGLESv2 '-Wl,-z,max-page-size=16384' '-Wl,--no-undefined' -o "$control/native.so"
    & "$llvm/llvm-objdump.exe" --no-show-raw-insn -d "$control/native.so" | Set-Content -Encoding ascii "$control/elf-disassembly.txt"
    $abi=(New-Item -Type Directory "$out/lib/arm64-v8a").FullName
    $syslib="$llvm/../sysroot/usr/lib/aarch64-linux-android/29"
    foreach($version in 2,3){
        & "$llvm/llvm-nm.exe" -D --defined-only "$syslib/libGLESv$version.so" | Set-Content -Encoding ascii "$out/gles$version.txt"
    }
    $so="$abi/librdprobe.so"
    & "$llvm/clang.exe" --target=aarch64-linux-android29 -std=c11 -Wall -Wextra -Werror -Oz -fPIC -shared -fvisibility=hidden -Inative/ios "-I$out" "-Wa,-I,$out" `
        "$src/host.c" "$src/application.c" "$src/probe.S" "$out/apple_draw.S" "$out/slots.S" -lGLESv2 `
        '-Wl,-z,max-page-size=16384' '-Wl,--no-undefined' '-Wl,-soname,librdprobe.so' -o "$out/symbols.so"
    & "$llvm/llvm-nm.exe" --print-size --defined-only "$out/symbols.so" | Set-Content -Encoding ascii "$out/symbols.txt"
    & "$llvm/llvm-strip.exe" -s "$out/symbols.so" -o $so
    & "$llvm/llvm-objdump.exe" --no-show-raw-insn -d $so | Set-Content -Encoding ascii "$out/elf-disassembly.txt"
    $segments=@((& "$llvm/llvm-readelf.exe" -l --wide $so) -match '^\s*LOAD\s')
    if(!$segments.Count -or ($segments -notmatch '\s0x4000\s*$') -or ($segments -match 'RWE')){throw 'Invalid ELF segments'}
    & "$llvm/llvm-nm.exe" -D --defined-only $so
    $null=New-Item -Type Directory "$out/classes","$out/dex"
    javac -encoding UTF-8 --release 17 -classpath $androidJar -d "$out/classes" "$src/Probe.java"
    jar --create --file "$out/classes.jar" -C "$out/classes" .
    & "$buildTools/d8.bat" --release --min-api 29 --lib $androidJar --output "$out/dex" "$out/classes.jar"
    & "$buildTools/aapt2.exe" link -I $androidJar --manifest "$src/AndroidManifest.xml" -o "$out/unsigned.apk"
    python "$src/verify.py" $out
    if($Warp){
        $angle=Get-ChildItem "$env:LOCALAPPDATA/Programs/Microsoft VS Code/*/libEGL.dll" |
            Where-Object { Test-Path "$($_.DirectoryName)/libGLESv2.dll" } |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty DirectoryName
        if(!$angle){throw 'Missing ANGLE libraries'}
        $preview="$ToolRoot/out/rd-preview"
        $bin="$ToolRoot/.tools/llvm-mingw-20261215-ucrt-x86_64/bin"
        $env:RD_WARP='1'
        $env:PATH="$angle;$env:PATH"
        & "$bin/clang++.exe" -O2 -Wall -Wextra -Werror -std=c++20 -static -Inative/ios "-I$preview/include" "$src/warp.cpp" "$preview/libEGL.a" "$preview/libGLESv2.a" -o "$out/warp.exe"
        & "$out/warp.exe" "$out/frames.bin"
    }
    & "$buildTools/zipalign.exe" -f -P 16 4 "$out/unsigned.apk" "$out/aligned.apk"
    # Test-only key is local to this worktree and never packaged.
    $key="$PWD/out/ios-lab-debug.jks"
    $env:RD_LAB_PASS='android'
    if(!(Test-Path -LiteralPath $key)){
        keytool -genkeypair -keystore $key -storepass:env RD_LAB_PASS -keypass:env RD_LAB_PASS -keyalg RSA -keysize 2048 -validity 3650 -alias lab -dname "CN=RetroDroid local test" -noprompt
    }
    $apk="$out/RetroDroid-ARM64-Lab.apk"
    & "$buildTools/apksigner.bat" sign --ks $key --ks-key-alias lab --ks-pass env:RD_LAB_PASS --out $apk "$out/aligned.apk"
    & "$buildTools/apksigner.bat" verify --verbose $apk
    & "$buildTools/zipalign.exe" -c -P 16 4 $apk
    python "$src/verify.py" $out $apk
    & "$buildTools/aapt2.exe" dump badging $apk | Select-String -Pattern "^package:|^launchable-activity:|^native-code:"
    Write-Output "PASS signed lab APK $apk"
} finally {Pop-Location}
