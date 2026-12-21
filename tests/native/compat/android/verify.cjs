// Read only a merged, offline Android lab image, never a physical drive.
const fs = require('node:fs/promises');
const path = require('node:path');
const {withMountedDisk} = require(path.resolve('package/index.js'));

async function verify(image) {
    if (!/^result-[0-9a-f]+\.img$/.test(image)) throw Error('expected a local lab result image');
    const file = await fs.open(image, 'r');
    try {
        // ext2fs updates atime on reads. Discard these writes on this read-only view.
        await withMountedDisk({read: file.read.bind(file), flush: async()=>{}, write:async()=>{}},
            0, async ({promises: disk}) => {
                const root = '/data/local.rd.armcheck/files';
                const result = await disk.readFile(root + '/result.txt');
                console.log(result.trim());
                if (!/^BOOT\nCREATE\nJNI32\nRESUME\nDRAW [1-9]\d*x[1-9]\d*\n$/.test(result))
                    throw Error('incomplete or duplicate boot record');
            });
    } finally {
        await file.close();
    }
}
verify(process.argv[2]).catch(error => {console.error(error.message); process.exitCode=1;});
