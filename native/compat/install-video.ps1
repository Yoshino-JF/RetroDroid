$ErrorActionPreference='Stop'
$dest="$PSScriptRoot/../../.tools/ffmpeg-core-0.12.10"
if(Test-Path $dest){throw "Target exists: $dest"}
$dir=(New-Item -ItemType Directory $dest).FullName
$file="$dir/core.tgz"
& curl.exe -fsS --max-time 50 --max-filesize 40000000 'https://registry.npmjs.org/@ffmpeg/core/-/core-0.12.10.tgz' --output $file
if($LASTEXITCODE){throw 'Cannot download ffmpeg wasm'}
$hash=[Convert]::ToBase64String([Convert]::FromHexString((Get-FileHash $file -Algorithm SHA512).Hash))
if($hash -cne 'dzNplnn2Nxle2c2i2rrDhqcB19q9cglCkWnoMTDN9Q9l3PvdjZWd1HfSPjCNWc/p8Q3CT+Es9fWOR0UhAeYQZA=='){throw 'Unexpected ffmpeg archive digest'}
& tar.exe -xzf $file -C $dir package/dist/umd/ffmpeg-core.js package/dist/umd/ffmpeg-core.wasm package/package.json
if($LASTEXITCODE){throw 'Cannot extract ffmpeg wasm'}
Get-ChildItem "$dir/package/dist/umd" | Select-Object Name,Length
