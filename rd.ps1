#requires -Version 7.3
param([ValidateSet('Doctor','Setup','Build','Test','All')][string]$Task='Doctor')
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Push-Location $PSScriptRoot
try {
    $version=(Get-Content VERSION -Raw).Trim()
    $tools=Get-Content toolchain.json -Raw | ConvertFrom-Json
    Write-Output "RetroDroid $version | $Task | $PSScriptRoot"
    foreach($exe in 'git','python','node','java','javac','jar','tar.exe'){
        $null=Get-Command $exe -CommandType Application -ErrorAction Stop
    }
    python -c 'import sys; sys.exit(0 if sys.version_info >= (3,12) else "Python 3.12+ required")'
    node -e 'if(Number(process.versions.node.split(".")[0])<24) throw Error("Node.js 24+ required")'
    $javac=(& javac -version 2>&1 | Out-String)
    if($javac -notmatch 'javac (\d+)' -or [int]$Matches[1] -lt 17){throw 'JDK 17+ required'}
    $required=@("sdk/platforms/$($tools.sdk)/android.jar","sdk/build-tools/$($tools.buildTools)/aapt2.exe",
        "sdk/ndk/$($tools.ndk)/toolchains/llvm/prebuilt/windows-x86_64/bin/clang++.exe",
        "sdk/cmake/$($tools.cmake)/bin/cmake.exe","sdk/cmake/$($tools.cmake)/bin/ninja.exe","rust/bin/rustc.exe")
    foreach($target in $tools.targets){$required+="rust/lib/rustlib/$target/lib/libstd-*.rlib"}
    if($Task -ne 'Setup'){
        $required+=@("$($tools.boost)/boost/version.hpp","$($tools.llvmMingw)/bin/clang++.exe",
                     'reference/mc2-runtime/.git','reference/dynarmic/.git')
    }
    $missing=@($required | Where-Object {!(Test-Path ".tools/$_")})
    if($missing){throw "Missing .tools dependencies: $($missing -join ', ')"}
    $rust=(& .tools/rust/bin/rustc.exe -V).Split(' ')[1]
    if($rust -ne $tools.rust){throw "Expected rustc $($tools.rust), found $rust"}
    if($Task -ne 'Setup'){
        foreach($ref in 'dynarmic','mc2-runtime'){
            $pin=if($ref -eq 'dynarmic'){$tools.dynarmic}else{$tools.runtime}
            if((git -C ".tools/reference/$ref" rev-parse HEAD) -ne $pin){throw "Revision mismatch for $ref"}
        }
    }
    Write-Output "PASS SDK $($tools.sdk), NDK $($tools.ndk), Rust $rust and $($tools.targets.Count) standard libraries"
    if($Task -eq 'Doctor'){return}

    $run=(New-Item -Type Directory "out/verify-$([guid]::NewGuid().ToString('N'))" -Force).FullName
    Write-Output "Logs $run"
    function Invoke-RetroCheck([string]$Label,[string]$Script,[string[]]$Options=@()){
        $log="$run/$Label.log"
        try { & pwsh -NoProfile -File $Script @Options *> $log }
        catch {Get-Content $log -Tail 18; throw}
        Write-Output "PASS $Label"
    }
    if($Task -eq 'Setup'){Invoke-RetroCheck native ./verify-native.ps1 -Options '-Setup';return}
    if($Task -in 'Build','All'){Invoke-RetroCheck native ./verify-native.ps1 -Options '-Build'}
    if($Task -eq 'Build'){return}
    foreach($dir in 'dyn-host','dynarmic-arm64'){
        if(!(Test-Path "out/$dir/src/dynarmic/libdynarmic.a")){throw "Missing $dir. Run ./rd.ps1 Build first."}
    }
    Invoke-RetroCheck core ./native/compat/build.ps1
    $stage=Get-Content "$run/core.log" -First 1
    python -B tests/native/compat/check_pack.py "$stage/smoke.exe"
    Invoke-RetroCheck host ./tests/native/compat/host/build.ps1
    Invoke-RetroCheck unity4 ./tests/native/compat/unity4/build.ps1
    python -B tests/native/compat/host/test_gles_report.py
    Write-Output "PASS RetroDroid $version regression suite"
} finally {Pop-Location}
