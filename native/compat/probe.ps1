#requires -Version 7
param([Parameter(Mandatory)][string]$Core,[Parameter(Mandatory)][string]$Report,
      [Parameter(Mandatory)][string]$Plan,[switch]$LoadOnly,[switch]$Surface,[string]$Assets,[string]$Apk,
      [ValidateRange(0,120)][int]$Frames=0,[switch]$TraceGraphics,[switch]$Lifecycle,
      [string]$MovieCache,[switch]$CompareResources,[switch]$DexCallbacks)
$ErrorActionPreference='Stop'
if($Lifecycle -and (!$Frames -or $LoadOnly)){throw 'Lifecycle requires Frames and initialization'}
if($MovieCache -and !$Lifecycle){throw 'Movie comparison requires Lifecycle'}
if($CompareResources -and (!$MovieCache -or $Assets)){throw 'Comparison requires MovieCache without Assets'}
$PSNativeCommandUseErrorActionPreference=$false
$pkg=Get-Content -LiteralPath "$Report/package.json" -Raw | ConvertFrom-Json
$dex=Get-Content -LiteralPath "$Report/jni.json" -Raw | ConvertFrom-Json
$config=Get-Content -LiteralPath $Plan -Raw | ConvertFrom-Json
if($pkg.package -cne $config.package -or $pkg.version -cne $config.version -or
    $pkg.apkSha256 -ne $config.apkSha256 -or $dex.package -cne $pkg.package){throw 'Plan does not match inspection'}
$run=(New-Item -ItemType Directory -Path "$PSScriptRoot/../../out/probe-$([guid]::NewGuid().ToString('N'))").FullName
$stage=$run
. "$PSScriptRoot/../../env.ps1"
$env:RD_PROBE_GL=$null
if($Frames){$Surface=$true}
if($Surface){
    if($LoadOnly){throw 'Surface requires initialization'}
    $angle=Get-ChildItem "$env:LOCALAPPDATA/Programs/Microsoft VS Code/*/libEGL.dll" |
        Where-Object {Test-Path "$($_.DirectoryName)/libGLESv2.dll"} |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty DirectoryName
    if(!$angle){throw 'Missing ANGLE libraries'}
    $env:RD_PROBE_GL=(Resolve-Path -LiteralPath "$Core/probe-gles.exe").Path
    $env:RD_PROBE_DRIVER=$angle
    $env:RD_PROBE_SIZE=$config.dimensions -join 'x'
}
Write-Output $run
Copy-Item -LiteralPath "$Core/probe.wasm" -Destination $stage
$names=@($config.modules)
$lines=@($config.package,$config.data,($names -join ' '))
if($TraceGraphics){
    if(!$Surface){throw 'TraceGraphics requires Surface or Frames'}
    $lines+='@trace-graphics'
}
$dexInput="$Report/classes.dex"
if($DexCallbacks){
    if($LoadOnly -or !$Apk -or !$config.dexCallbacks -or $config.dexCallbacks.Count -gt 16){
        throw 'Need APK and explicit DEX byte callbacks for initialization'
    }
    if((Get-FileHash -LiteralPath $Apk).Hash -ne $pkg.apkSha256){throw 'DEX callback APK mismatch'}
    $z=[IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Apk))
    try{
        $entries=@($z.Entries|Where-Object FullName -CEQ 'classes.dex')
        if($entries.Count -ne 1 -or $entries[0].Length -lt 112 -or $entries[0].Length -gt 16MB){
            throw 'Missing, duplicate or oversized primary DEX'
        }
        $dexInput="$stage/callback.dex"
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entries[0],$dexInput,$false)
    }finally{$z.Dispose()}
    if((Get-FileHash -LiteralPath $dexInput).Hash -ne (Get-FileHash -LiteralPath "$Report/classes.dex").Hash){
        throw 'DEX differs from inspected input'
    }
    foreach($key in $config.dexCallbacks){
        if($key -cnotmatch '^[a-zA-Z0-9_/]+\.[a-zA-Z0-9_]+\(\)\[B$'){throw 'Invalid DEX byte callback'}
        $lines+='@dex '+$config.package.Replace('.','/')+'/'+$key
    }
    if($Lifecycle -and $config.activityGetter){
        $binding=$config.activityGetter.field
        if($binding -cnotmatch '^[a-zA-Z0-9_]+$'){throw 'Invalid DEX reference field'}
        $lines+='@dex-reference '+$binding
    }
}
if($MovieCache){
    $v=$config.movieComparison
    if(!$v -or $v.entry -cnotmatch '^[a-zA-Z0-9_-]+\.mp4$' -or $v.sourceRoot -cnotmatch '^[a-zA-Z0-9_-]+$' -or
       $v.request -cnotmatch '^[a-zA-Z0-9/]+\.[a-zA-Z0-9]+\(\)V$' -or $v.completion -cnotmatch '^[a-zA-Z0-9/]+ [a-zA-Z0-9]+ \(\)V$'){
        throw 'Invalid movie plan'
    }
    $moviePath=(Resolve-Path -LiteralPath $MovieCache).Path
    if((Get-FileHash -LiteralPath $moviePath).Hash -ne $v.sourceSha256){throw 'Wrong comparison movie archive'}
    $movieIndex=$lines.Count
    $lines+='@movie'
}
for($i=0;$i -lt $names.Count;$i++){
    $name=$names[$i]
    if($name -cnotmatch '^lib[A-Za-z0-9_]+\.so$'){throw 'Unexpected module name'}
    $matchesInApk=@($pkg.libraries|Where-Object path -CEQ "lib/armeabi-v7a/$name")
    if($matchesInApk.Count -ne 1){throw "Expected one $name"}
    $lib=$matchesInApk[0]
    $id=[array]::IndexOf($pkg.libraries,$lib)
    $target="$stage/module$i.bin"
    Copy-Item -LiteralPath "$Report/lib$id.so" -Destination $target
    if((Get-FileHash $target).Hash -ne $lib.sha256){throw "Module mismatch $name"}
}
if(!$LoadOnly){
    $calls=@($config.calls)
    if($Surface){$calls+=@($config.surface)}
    if($Lifecycle){
        if(!$config.surface -or !$config.resize -or !$config.frame -or $config.dimensions.Count -ne 2){
            throw 'Lifecycle requires surface, resize, frame and dimensions'
        }
        $lines+=('@lifecycle '+($config.dimensions -join ' ')+" $Frames "+@($config.calls).Count+
            ' '+@($config.surface).Count+' '+@($config.resize).Count)
        $calls+=@($config.resize)
        $calls+=@($config.frame)
        if($MovieCache){$calls+=@($v.completion)}
    }elseif($Frames){
        if(!$config.frame){throw 'Missing frame callback'}
        $calls+=@($config.resize)
        for($i=0;$i -lt $Frames;$i++){
            $calls+=@($config.frame)
            $calls+='@present'
        }
    }
    $callIndex=0
    foreach($call in $calls){
        $callIndex++
        if(!$Lifecycle -and $call -ceq '@present'){$lines+='@present';continue}
        $parts=$call -split ' '
        $cls=$config.package.Replace('.','/')+'/'+$parts[0]
        $row=@($dex.rows | Where-Object {$_.cls -ceq $cls -and $_.name -ceq $parts[1] -and $_.descriptor -ceq $parts[2]})
        if($row.Count -ne 1 -or !$row[0].static -or $row[0].status -cne 'name-match' -or $row[0].owners.Count -ne 1){throw "Unverified DEX declaration $call"}
        $owner=[IO.Path]::GetFileName($row[0].owners[0])
        if($owner -cnotin $names){throw "Owner not loaded for $call"}
        $verified="$owner $cls "+($parts[1..($parts.Count-1)] -join ' ')
        if($MovieCache -and $callIndex -eq $calls.Count){
            $lines[$movieIndex]='@movie '+$config.package.Replace('.','/')+'/'+$v.request+' '+$verified
        }else{$lines+=$verified}
    }
}
$raw=@()
if(!$LoadOnly -and $config.rawCallbacks){
    if(!$Apk -or (Get-FileHash -LiteralPath $Apk).Hash -ne $pkg.apkSha256){throw 'Need inspected APK for raw resources'}
    . "$PSScriptRoot/sdk-apk.ps1"
    $table=Invoke-CompatApkTool $Apk $stage {
        param($file)
        & "$buildTools/aapt.exe" dump resources $file
        if($LASTEXITCODE){throw 'Cannot read resources'}
    }
    $z=[IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Apk))
    try {
        foreach($item in $config.rawCallbacks){
            $file=$item.entry
            if($file -cnotmatch '^res/raw/[a-z0-9_]+\.[a-z0-9]+$' -or $raw.Count -ge 16){throw 'Unsupported resource'}
            $spec="resource $($item.id) $($pkg.package):raw/$([IO.Path]::GetFileNameWithoutExtension($file)):"
            if(!($table|Select-String -SimpleMatch $spec)){throw 'Missing resource ID'}
            $entry=$z.GetEntry($file)
            if(!$entry -or $entry.Length -gt 16MB){throw 'Missing or oversized raw resource'}
            $slot=18+$raw.Count
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,"$stage/raw$slot.bin",$false)
            $raw+=($config.package.Replace('.','/')+'/'+$item.method+" "+$slot)
        }
    }finally{$z.Dispose()}
}
$raw|Set-Content "$stage/raw.txt" -Encoding utf8NoBOM
$assetArgs=@()
if($Assets){
    $path=(Resolve-Path -LiteralPath $Assets).Path
    if((Get-FileHash -LiteralPath $path).Hash -ne $config.dataSha256){throw 'Wrong cache for this plan'}
    $assetArgs=@($path)
}
& "$buildTools/dexdump.exe" -d $dexInput | Set-Content "$stage/dex.txt" -Encoding utf8NoBOM
if($LASTEXITCODE){throw 'DEX disassembly failed'}
if($MovieCache){
    $dump=Get-Content "$stage/dex.txt" -Raw
    $decl=$config.package+'.'+$v.request.Replace('/','.').Replace('()V',':()V')
    $start=[regex]::Match($dump,'\] '+[regex]::Escape($decl)+'(?<body>(?:\r?\n[0-9a-f]+:[^\n]*)+)')
    $asset=$config.data+$v.entry
    if(!$start.Success -or !$start.Groups['body'].Value.Contains('"'+$asset+'"')){throw 'Movie path differs from DEX'}
    @{root=$v.sourceRoot;entry=$v.entry;compare=[bool]$CompareResources}|ConvertTo-Json -Compress|Set-Content "$stage/movie.json" -Encoding utf8NoBOM
    $assetArgs+=@('--movie',$moviePath)
}
if($Lifecycle -and $config.surfaceModes){
    $mode=$config.surfaceModes
    $dump=Get-Content "$stage/dex.txt" -Raw
    $setter=$mode.setter.Split('.')
    if($setter.Count -ne 2){throw 'Invalid display setter'}
    $target='L'+$config.package.Replace('.','/')+'/'+$setter[0]+';.'+$setter[1]+':(I)V'
    $bindings=foreach($key in 'mono','stereo'){
        $val=[int]($key -eq 'stereo')
        $decl=$config.package+'.'+$mode.$key+':()V'
        $match=[regex]::Match($dump,'\] '+[regex]::Escape($decl)+'(?<body>(?:\r?\n[0-9a-f]+:[^\n]*)+)')
        $body=$match.Groups['body'].Value
        $argReg=[regex]::Match($body,"\|0000: const/4 (v\d+), #int $val ").Groups[1].Value
        if(!$argReg -or !$body.Contains('invoke-static {'+$argReg+'}, '+$target+' ') -or
            !$body.Contains('sput-boolean '+$argReg+', ') -or !$body.Contains('return-void')){
            throw 'Unverified display mode callback'
        }
        $config.package.Replace('.','/')+'/'+$mode.$key+'()V'
    }
    $bindings | Set-Content "$stage/display.txt" -Encoding utf8NoBOM
}
if($config.activityGetter){
    $g=$config.activityGetter
    $class=$config.package+'.'+$g.class
    $internal=$class.Replace('.','/')
    $field='L'+$internal+';.'+$g.field+':L'+$internal+';'
    $getter=$class+'.'+$g.method+':()Landroid/app/Activity;'
    $dump=Get-Content "$stage/dex.txt" -Raw
    $readField='sget-object v0, '+[regex]::Escape($field)+' [^\n]*\n[^\n]*\|'
    $logged='0002: if-nez v0, 000b [^\n]*\n[^\n]*\|0004: sget-object v0, Ljava/lang/System;\.out:Ljava/io/PrintStream; [^\n]*\n[^\n]*\|0006: const-string v1, "[^"\r\n]*" [^\n]*\n[^\n]*\|0008: invoke-virtual \{v0, v1\}, Ljava/io/PrintStream;\.println:\(Ljava/lang/String;\)V [^\n]*\n[^\n]*\|000b: '+$readField+'000d'
    $decl=[regex]::Escape($getter)+'\r?\n[^\n]*\|0000: '+$readField+'(?:0002|'+$logged+'): return-object v0\s*\n\s*catches\s*:\s*\(none\)'
    $create=[regex]::Match($dump,'registers\s*:\s*(\d+)\s+ins\s*:\s*2\s+outs\s*:\s*\d+\s+insns size[^\n]*\n[^\n]*\] '+[regex]::Escape($class+'.onCreate:(Landroid/os/Bundle;)V')+'(?<body>(?:\r?\n[0-9a-f]+:[^\n]*)+)')
    $receiver=[int]$create.Groups[1].Value-2
    if(!($pkg.launch -match [regex]::Escape("launchable-activity: name='$class'")) -or
       $dump -cnotmatch $decl -or !$create.Success -or
       !$create.Groups['body'].Value.Contains("sput-object v$receiver, "+$field)){throw 'Unverified activity getter'}
    ($internal+'.'+$g.method+'()Landroid/app/Activity;')|Set-Content "$stage/activity.txt" -Encoding utf8NoBOM
}
$lines|Set-Content -LiteralPath "$stage/plan.txt" -Encoding utf8NoBOM
$CoreForCapture=(Resolve-Path -LiteralPath $Core).Path
Push-Location $run
try{
    node "$PSScriptRoot/probe.mjs" @assetArgs 2>&1 | Set-Content -LiteralPath probe.log -Encoding utf8NoBOM
    $code=$LASTEXITCODE
    $code | Set-Content -LiteralPath exit.txt
    if($Frames){
        foreach($rgba in Get-ChildItem -LiteralPath . -File -Filter 'frame-*.rgba'){
            & java -cp $CoreForCapture FramePng $rgba.FullName ($rgba.BaseName+'.png') $config.dimensions[0] $config.dimensions[1]
            if($LASTEXITCODE){throw "Failed frame conversion $($rgba.Name)"}
        }
    }
    if(Test-Path probe.log){Get-Content probe.log -Tail 24}
    if($code){throw "Isolated probe exit $code"}
    if(!(Select-String -Path probe.log -SimpleMatch 'PASS guest probe returned')){throw 'Missing completion marker'}
}finally{Pop-Location}
