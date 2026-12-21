#requires -Version 7.0
# Run in a separate pwsh. Static inspection only, including signature verification.
param([Parameter(Mandatory)][string]$Apk,[Parameter(Mandatory)][string]$Core,
      [string]$DataZip,[ValidatePattern('^[0-9a-fA-F]{64}$')][string]$PublisherCert)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$apkPath=(Resolve-Path -LiteralPath $Apk).Path
$corePath=(Resolve-Path -LiteralPath $Core).Path
if($DataZip){$dataPath=(Resolve-Path -LiteralPath $DataZip).Path}
Push-Location "$PSScriptRoot/../.."
try{
    . ./env.ps1
    . "$PSScriptRoot/sdk-apk.ps1"
    $d=(New-Item -ItemType Directory -Path ('out/inspect-'+[guid]::NewGuid().ToString('N'))).FullName
    Write-Output $d
    $env:TEMP=$env:TMP=$d
    $badging=Invoke-CompatApkTool $apkPath $d {param($file) & "$buildTools/aapt.exe" dump badging $file}
    if($badging[0] -cnotmatch "^package: name='([^']+)' versionCode='(\d+)' versionName='([^']*)'"){throw 'Cannot identify package'}
    $package=$Matches[1];$code=$Matches[2];$version=$Matches[3]
    $cert=& java --enable-native-access=ALL-UNNAMED -jar "$buildTools/lib/apksigner.jar" verify --print-certs $apkPath
    $cert|Set-Content "$d/signer.txt"
    $signers=@($cert|ForEach-Object {if($_ -match 'certificate SHA-256 digest: ([a-f0-9]{64})$'){$Matches[1]}})
    if(!$signers.Count){throw 'Signer missing'}
    $testKey=$signers -contains 'a40da80a59d170caa950cf15c18c454d47a39b26989d8b640ecd745ba71bf5dc'
    if($PublisherCert -and $testKey){throw 'AOSP test certificate is not publisher identity'}
    if($PublisherCert -and ($signers.Count -ne 1 -or $signers[0] -ne $PublisherCert)){throw 'Signer mismatch'}
    $result=[ordered]@{package=$package;version=$version;code=$code;apkSha256=(Get-FileHash -LiteralPath $apkPath).Hash;
        signers=$signers;aospTestKey=$testKey;publisherMatched=[bool]$PublisherCert;staticOnly=$true;
        launch=@($badging|Where-Object {$_ -match '^(launchable-activity|native-code|sdkVersion):'});
        libraries=@();data=$null}
    $zip=[IO.Compression.ZipFile]::OpenRead($apkPath)
    try{
        $dexFiles=@()
        $dexEntries=@($zip.Entries|Where-Object {$_.FullName -cmatch '^classes(?:[2-9]|[1-9]\d+)?\.dex$'})
        $result.extraDex=@($zip.Entries|Where-Object {
            $_.FullName -match '\.dex$' -and $_.FullName -cnotmatch '^classes(?:[2-9]|[1-9]\d+)?\.dex$'
        }|ForEach-Object {$_.FullName})
        if($result.extraDex.Count -gt 128){throw 'Too many nonstandard DEX entries'}
        if($dexEntries.Count -gt 32 -or @($dexEntries.FullName|Sort-Object -Unique).Count -ne $dexEntries.Count){throw 'Suspicious or duplicate DEX paths'}
        $dexBytes=0
        foreach($entry in $dexEntries){
            $dexBytes+=$entry.Length
            if($dexBytes -gt 128MB){throw 'DEX extraction budget exceeded'}
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,"$d/$($entry.FullName)")
            $dexFiles+=$entry.FullName
        }
        $entries=@($zip.Entries|Where-Object {$_.FullName -cmatch '^lib/[^/]+/[^/]+\.so$'})
        if($entries.Count -gt 128 -or @($entries.FullName|Sort-Object -Unique).Count -ne $entries.Count){throw 'Suspicious or duplicate library paths'}
        $total=0
        foreach($entry in $entries){
            $info=[ordered]@{path=$entry.FullName;size=$entry.Length;elf=$null}
            if($entry.FullName -cmatch '^lib/armeabi(-v7a)?/'){
                $total+=$entry.Length
                if($entry.Length -gt 64MB -or $total -gt 256MB){throw 'Library extraction budget exceeded'}
                $name='lib'+$result.libraries.Count
                $file="$d/$name.so"
                [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$file)
                $info.sha256=(Get-FileHash -LiteralPath $file).Hash
                node native/compat/elf.mjs "$llvm/llvm-readelf.exe" $file $corePath "$d/$name.json"
                $info.elf="$name.json"
                $elf=Get-Content "$d/$name.json" -Raw | ConvertFrom-Json
                "$($entry.FullName) imports=$($elf.imported.Count) missing=$($elf.missing.Count) JNI=$($elf.jni.Count) GL=$($elf.gl.Count) oldOverlap=$($elf.oldOverlap) headroom=$($elf.headroom) blockers=$($elf.blockers -join ',')"
            }
            $result.libraries+=$info
        }
    }finally{$zip.Dispose()}
    if($DataZip){
        $data=[IO.Compression.ZipFile]::OpenRead($dataPath)
        try{
            $roots=@($data.Entries|ForEach-Object {($_.FullName -split '[/\\]')[0]}|Sort-Object -Unique)
            $result.data=@{sha256=(Get-FileHash -LiteralPath $dataPath).Hash;entries=$data.Entries.Count;roots=$roots;pairing='unverified'}
        }finally{$data.Dispose()}
    }
    $result|ConvertTo-Json -Depth 6|Set-Content "$d/package.json"
    node native/compat/inspect-jni.mjs "$buildTools/dexdump.exe" $d @dexFiles
    Invoke-CompatApkTool $apkPath $d {
        param($file)
        node native/compat/inspect-entry.mjs "$buildTools/aapt.exe" "$buildTools/dexdump.exe" $d $file @dexFiles
    }
    "PASS static only $package $version publisherMatched=$($result.publisherMatched) aospTestKey=$testKey"
}finally{Pop-Location}
