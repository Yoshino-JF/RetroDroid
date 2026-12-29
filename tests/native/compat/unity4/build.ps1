#requires -Version 7.3
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Push-Location "$PSScriptRoot/../../../.."
try {
    . ./env.ps1
    $classes=(New-Item -Type Directory "out/unity4-$([guid]::NewGuid().ToString('N'))").FullName
    python -B "$PSScriptRoot/test_stage.py"
    $tests=Get-ChildItem "$PSScriptRoot/*Check.java"
    javac --release 17 -encoding UTF-8 -d $classes native/compat/unity4/DisplayProfile.java native/compat/unity4/WindowStats.java @($tests.FullName)
    foreach ($test in $tests) {
        java -ea -cp $classes "local.retrodroid.host.$($test.BaseName)"
    }
} finally {Pop-Location}
