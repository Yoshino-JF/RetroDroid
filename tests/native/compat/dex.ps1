#requires -Version 7.0
# Run from the workspace root. D8 processes only our own synthetic fixture.
param([Parameter(Mandatory)][string]$OutDir)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
. ./env.ps1
$d=(New-Item -ItemType Directory "$OutDir/dex-check").FullName
$env:TEMP=$env:TMP=$d
javac --release 8 -Xlint:-options -g:none -d $d tests/native/compat/CallbackFixture.java
& "$buildTools/d8.bat" --min-api 21 --lib $androidJar --output $d "$d/CallbackFixture.class"
$env:DEX_FIXTURE="$d/classes.dex"
& .tools/rust/bin/rustc.exe --edition=2021 --cfg test_fixture --target wasm32-unknown-unknown --crate-type cdylib -C panic=abort -C opt-level=1 -C link-arg=--max-memory=33554432 tests/native/compat/dex-check.rs -o "$d/test.wasm"
node --input-type=module -e "import fs from 'node:fs';const m=new WebAssembly.Module(fs.readFileSync(process.argv[1]));if(WebAssembly.Module.imports(m).length||new WebAssembly.Instance(m).exports.check()!==1)throw Error('DEX self-test failed');console.log('PASS DEX 035 callback state, cold reset, restricted imports, rollback, invalid types and bounds')" "$d/test.wasm"
