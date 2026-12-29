// Shared source stage. Keep incompatible on-disk formats separate.
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const read = name => fs.readFileSync(name,'utf8').replaceAll('\r\n','\n');
const source = name => read(new URL(name,import.meta.url));
function once(text, marker, replacement) {
    if (text.split(marker).length !== 2) throw Error('Unexpected profile source layout');
    return text.replace(marker,replacement);
}

export function stageStorage(dir, variant) {
    const file = path.join(dir,'profile.rs');
    const base = source('profile-base.rs');
    if (variant === 'mc2') {
        // MC2 adds methods inside impl Profile and keeps its own import checks.
        const existing = read(file);
        const split = existing.indexOf('    fn import(&mut self,');
        if (split<0 || existing.slice(0,split)+'}\n' !== base)
            throw Error('Review MC2 profile drift before replacing the shared prefix');
        fs.writeFileSync(file,base.slice(0,-2)+existing.slice(split));
        return;
    }
    if (variant !== 'compat') throw Error('Unknown storage profile');
    let profile = once(base,'b"RDMC2105\\x01"','b"RDCOMPAT\\x01"');
    const start = '    let mut b = MAGIC.to_vec();';
    profile = once(profile,start,'    if files.len()>128 {return Err(io::Error::other("too many save files"));}\n'+start);
    fs.writeFileSync(file,profile+'#[cfg(any(compat_probe,compat_test))]\ninclude!("probe_saves.rs");\n');
    for(const name of ['storage.rs','amz.rs','probe_saves.rs'])
        fs.writeFileSync(path.join(dir,name),source(name));
}

if (process.argv[1] && path.resolve(process.argv[1])===fileURLToPath(import.meta.url)) {
    const [, ,dir,variant]=process.argv;
    if(!dir || !fs.existsSync(path.join(dir,'lib.rs')) || path.basename(dir)!=='src')
        throw Error('Expected a staged Rust source directory');
    stageStorage(dir,variant);
}
