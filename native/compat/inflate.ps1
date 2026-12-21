# Pinned pure-Rust dependencies, compiled directly with the project's rustc.
# Checksums from the crates.io sparse index. Never run external build scripts.
function Get-InflateSource([string]$Name,[string]$Version,[string]$Sha256) {
    $id="$Name-$Version"
    $cache=Join-Path $PWD ".tools/compat-crates"
    [IO.Directory]::CreateDirectory($cache) | Out-Null
    $crate=Join-Path $cache "$id.crate"
    if(!(Test-Path -LiteralPath $crate)){
        $download=Join-Path $env:TEMP "$id.download"
        Invoke-WebRequest -Uri "https://static.crates.io/crates/$Name/$id.crate" -OutFile $download -TimeoutSec 40
        if((Get-FileHash -LiteralPath $download).Hash -ne $Sha256){throw "Download checksum mismatch for $id"}
        try {[IO.File]::Copy($download,$crate,$false)}catch{if(!(Test-Path -LiteralPath $crate)){throw}}
    }
    if((Get-FileHash -LiteralPath $crate).Hash -ne $Sha256){throw "Cache checksum mismatch for $id"}
    tar.exe -xzf $crate -C $env:TEMP
    if($LASTEXITCODE){throw "Cannot extract $id"}
    Join-Path $env:TEMP "$id/src/lib.rs"
}
function Initialize-InflateSources {
    $script:adlerSource=Get-InflateSource adler2 2.0.1 '320119579fcad9c21884f5c4861d16174d0e06250625266f50fe6898340abefa'
    $script:inflateSource=Get-InflateSource miniz_oxide 0.8.9 '1fa76a2c86f704bdb222d66965fb3d63269ce38518b83cb0575fca855ebb6316'
}
function Build-InflateLibrary([string]$Target) {
    $dest=Join-Path $env:TEMP $Target
    [IO.Directory]::CreateDirectory($dest) | Out-Null
    $opts=@('--edition=2021','--crate-type=rlib','-C','opt-level=2','-C','panic=abort','--target',$Target)
    & $rust @opts --crate-name adler2 $adlerSource -o "$dest/libadler2.rlib"
    & $rust @opts --crate-name miniz_oxide --cfg 'feature="with-alloc"' --extern "adler2=$dest/libadler2.rlib" $inflateSource -o "$dest/libminiz_oxide.rlib"
    @('-L',"dependency=$dest",'--extern',"miniz_oxide=$dest/libminiz_oxide.rlib")
}
