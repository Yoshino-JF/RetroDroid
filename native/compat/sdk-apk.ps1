# Windows aapt can reject non-ASCII absolute paths. Keep the original path for
# .NET and Java. Only bridge the SDK tool's argv in a private run directory.
function Invoke-CompatApkTool {
    param([string]$Source,[string]$WorkDir,[scriptblock]$Action)
    $sourcePath=(Resolve-Path -LiteralPath $Source).Path
    if(!$IsWindows -or $sourcePath -cnotmatch '[^\x00-\x7f]'){
        & $Action $sourcePath
        return
    }
    $temporary=Join-Path $WorkDir ("sdk-"+[guid]::NewGuid().ToString('N')+".apk")
    if($temporary -cmatch '[^\x00-\x7f]'){throw 'Windows SDK tool requires an ASCII staging path'}
    [IO.File]::Copy($sourcePath,$temporary,$false)
    try {
        & $Action $temporary
    } finally {
        Remove-Item -LiteralPath $temporary -Force
    }
}
