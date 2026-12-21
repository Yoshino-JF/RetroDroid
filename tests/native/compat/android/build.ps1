#requires -Version 7.0
# Only for the disposable emulator. Never installs to a device.
param([Parameter(Mandatory)][string]$OutDir)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
. "$PSScriptRoot/../../../../env.ps1"
$w=(New-Item -ItemType Directory -Path $OutDir).FullName
$env:TEMP=$env:TMP=$w
New-Item -ItemType Directory "$w/classes","$w/dex","$w/lib/armeabi-v7a" | Out-Null
& "$llvm/clang.exe" --target=armv7a-linux-androideabi24 -O2 -shared -fPIC -Wall -Werror "$PSScriptRoot/check.c" -o "$w/lib/armeabi-v7a/librdcheck.so"
javac --release 8 -Xlint:-options -g:none -classpath $androidJar -d "$w/classes" "$PSScriptRoot/Check.java" "$PSScriptRoot/Boot.java"
jar --create --file "$w/test.jar" -C "$w/classes" .
& "$buildTools/d8.bat" --min-api 24 --lib $androidJar --output "$w/dex" "$w/test.jar"
& "$buildTools/aapt2.exe" link -I $androidJar --manifest "$PSScriptRoot/AndroidManifest.xml" -o "$w/base.apk"
jar --update --no-compress --file "$w/base.apk" -C "$w/dex" classes.dex -C $w lib
& "$buildTools/zipalign.exe" -P 16 4 "$w/base.apk" "$w/aligned.apk"
keytool -genkeypair -keystore "$w/test.jks" -storepass android -keypass android -alias fixture -dname "CN=Disposable ARM fixture" -keyalg RSA -keysize 2048 -validity 30
& "$buildTools/apksigner.bat" sign --ks "$w/test.jks" --ks-pass pass:android --out "$w/check.apk" "$w/aligned.apk"
& "$buildTools/apksigner.bat" verify "$w/check.apk"
& "$buildTools/zipalign.exe" -c -P 16 4 "$w/check.apk"
$info=& "$buildTools/aapt.exe" dump badging "$w/check.apk"
if(!($info -match "^native-code: 'armeabi-v7a'\s*$") -or ($info -match 'android.permission.INTERNET')){throw 'Unexpected test APK'}
Write-Output "Verified $w/check.apk"
