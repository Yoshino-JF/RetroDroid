# Dot-source this script in PowerShell 7. Changes are process-local.
$rdTools = Get-Content -Raw -LiteralPath "$PSScriptRoot/toolchain.json" | ConvertFrom-Json
$env:ANDROID_HOME = "$PSScriptRoot\.tools\sdk"
$env:ANDROID_SDK_ROOT = $env:ANDROID_HOME
$env:ANDROID_USER_HOME = "$PSScriptRoot\.tools\user"
$env:ANDROID_CLI_HOME = $env:ANDROID_USER_HOME
$env:ANDROID_NDK_HOME = "$env:ANDROID_HOME\ndk\$($rdTools.ndk)"
$env:TEMP = $env:TMP = "$PSScriptRoot\.tools\tmp"
$buildTools = "$env:ANDROID_HOME\build-tools\$($rdTools.buildTools)"
$androidJar = "$env:ANDROID_HOME\platforms\$($rdTools.sdk)\android.jar"
$llvm = "$env:ANDROID_NDK_HOME\toolchains\llvm\prebuilt\windows-x86_64\bin"
$cmakeBin = "$env:ANDROID_HOME\cmake\$($rdTools.cmake)\bin"
$paths = @("$env:ANDROID_HOME\platform-tools", $buildTools, "$env:ANDROID_HOME\cmdline-tools\latest\bin", $cmakeBin, $llvm)
$env:Path = (($paths + ($env:Path -split ';')) | Select-Object -Unique) -join ';'
