# Dot-source this script in PowerShell 7. Changes are process-local.
$env:ANDROID_HOME = "$PSScriptRoot\.tools\sdk"
$env:ANDROID_SDK_ROOT = $env:ANDROID_HOME
$env:ANDROID_USER_HOME = "$PSScriptRoot\.tools\user"
$env:ANDROID_CLI_HOME = $env:ANDROID_USER_HOME
$env:ANDROID_NDK_HOME = "$env:ANDROID_HOME\ndk\29.0.14206865"
$env:TEMP = $env:TMP = "$PSScriptRoot\.tools\tmp"
$buildTools = "$env:ANDROID_HOME\build-tools\37.0.0"
$androidJar = "$env:ANDROID_HOME\platforms\android-37.0\android.jar"
$llvm = "$env:ANDROID_NDK_HOME\toolchains\llvm\prebuilt\windows-x86_64\bin"
$cmakeBin = "$env:ANDROID_HOME\cmake\3.31.6\bin"
$paths = @("$env:ANDROID_HOME\platform-tools", $buildTools, "$env:ANDROID_HOME\cmdline-tools\latest\bin", $cmakeBin, $llvm)
$env:Path = (($paths + ($env:Path -split ';')) | Select-Object -Unique) -join ';'
function Get-Mc2SdkPackages {
    $prior = $env:JAVA_TOOL_OPTIONS
    try {
        $env:JAVA_TOOL_OPTIONS = "$prior -Djna.boot.library.path=$PSScriptRoot\.tools\jna -Djna.nounpack=true"
        & "$env:ANDROID_HOME\cmdline-tools\latest\bin\android.exe" "--sdk=$env:ANDROID_HOME" sdk list
        if ($LASTEXITCODE) { throw "Android SDK inventory failed ($LASTEXITCODE)" }
    } finally { $env:JAVA_TOOL_OPTIONS = $prior }
}
function Assert-Mc2Manifest([string]$ApkFile) {
    $rows = & "$buildTools\aapt.exe" dump badging $ApkFile
    if ($LASTEXITCODE -or !($rows -match "^package: name='local.mc2.runner'") -or !($rows -match "^launchable-activity: name='local.mc2.runner.Runner'")) { throw 'Unexpected package or launcher' }
    $permissions = @($rows | Where-Object { $_ -match "^uses-permission[^:]*: name='([^']+)'" } | ForEach-Object { ($_ -split "'")[1] } | Sort-Object -Unique)
    $expected = @('android.permission.ACCESS_LOCAL_NETWORK','android.permission.ACCESS_NETWORK_STATE','android.permission.INTERNET')
    if (($permissions -join ',') -ne ($expected -join ',')) { throw "Unexpected permissions: $permissions" }
}
