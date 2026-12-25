// Generate the Android cache adapter in the build tree only.
import fs from 'node:fs';
import path from 'node:path';
import {createHash} from 'node:crypto';

const dir=process.argv[2];
const source='.tools/reference/dynarmic/src/dynarmic/backend/arm64/address_space.cpp';
let code=fs.readFileSync(source,'utf8').replaceAll('\r\n','\n');
if(createHash('sha256').update(code).digest('hex')!=='40bd4a8a6a88050218ff86e95b54f33d2edae27e352c8c5eb7b2e7bc5cc4abe6')
    throw Error('Recheck ARM64 branch relocations before changing the Dynarmic revision');
function edit(from,to){
    if(code.split(from).length!==2)throw Error('Unexpected Dynarmic cache layout');
    code=code.replace(from,()=>to);
}
edit('#include <cstdio>',`#include <cstdio>
#include <cstdlib>
#ifdef RD_CACHE_TEST
#include <android/log.h>
static thread_local unsigned rd_test;
extern "C" void rd_test_banks(unsigned state) { rd_test = state; }
#define RD_TRACE(msg) __android_log_write(ANDROID_LOG_INFO, "ArtJit", msg)
#else
#define RD_TRACE(msg) ((void)0)
#endif
static constexpr size_t bank = 96u << 20;
static constexpr size_t reserve = 1u << 20;`);
// B and BL have a signed 26-bit word displacement. Emit the shared prelude
// in the middle so it stays reachable from either end. Smaller caches retain
// upstream placement. No changes to AddressSpace layout or protection.
edit('    ASSERT_MSG(code_cache_size <= 128 * 1024 * 1024, "code_cache_size > 128 MiB not currently supported");',
`    if (code_cache_size == 2 * bank) {
        code.set_offset(bank);
        RD_TRACE("cache 2x96 MiB");
    } else if (code_cache_size > 128 * 1024 * 1024) {
        std::abort();
    }`);
edit('    return code_cache_size - static_cast<size_t>(code.offset());',
`    const auto pos = static_cast<size_t>(code.offset());
    const auto end = code_cache_size == 2 * bank && pos < bank ? bank : code_cache_size;
    return end - pos;`);
edit(`    if (GetRemainingSize() < 1024 * 1024) {
        ClearCache();
    }`,`#ifdef RD_CACHE_TEST
    // Synthetic JNI fixture only. Force distant links, rollover and eviction
    // without generating hundreds of MiB of guest instructions.
    if (rd_test && code_cache_size == 2 * bank) {
        switch (rd_test++) {
        case 1: code.set_offset(2 * bank - 2 * reserve); break;
        case 5: code.set_offset(2 * bank - reserve / 2); break;
        case 14: code.set_offset(bank - reserve / 2); rd_test = 0; break;
        }
    }
#endif
    if (GetRemainingSize() < reserve) {
        if (code_cache_size == 2 * bank && code.offset() >= static_cast<std::ptrdiff_t>(bank)) {
            // Upper bank full. Preserve its blocks and references while emitting below the prelude.
            RD_TRACE("cache rollover");
            code.set_offset(0);
        } else {
            RD_TRACE("cache full clear");
            ClearCache();
        }
    }
    const auto start = static_cast<size_t>(code.offset());`);
edit('    ASSERT(block_entries.insert',`    if (code_cache_size == 2 * bank && start < bank && static_cast<size_t>(code.offset()) >= bank)
        std::abort();
    ASSERT(block_entries.insert`);
// The normal unlinked path (NOP) writes the guest PC and dispatches by
// descriptor. Apply on initial link AND relink. ADRL remains in range.
edit(`            if (target_ptr) {
                c.B((void*)target_ptr);`,`            if (target_ptr && (code_cache_size != 2 * bank ||
                ((entry_point + ptr_offset < reinterpret_cast<CodePtr>(mem.ptr()) + bank) ==
                 (target_ptr < reinterpret_cast<CodePtr>(mem.ptr()) + bank)))) {
                c.B((void*)target_ptr);`);
edit('                c.NOP();',`                if (target_ptr) RD_TRACE("cross-bank dispatch");
                c.NOP();`);
// The ART runtime, its JIT and every call to it live on the same thread.
// Persist descriptors only. Re-emit against this process's memory and callbacks.
edit('AddressSpace::~AddressSpace() = default;',`AddressSpace::~AddressSpace() {
    if (rd_space == this) rd_space = nullptr;
}`);
edit('AddressSpace::AddressSpace(size_t code_cache_size)',`
static thread_local AddressSpace* rd_space = nullptr;
static thread_local bool rd_priming = false;
extern "C" void rd_block_seen(uint64_t key);
extern "C" int rd_prime_block(uint64_t key) {
    if (!rd_space || rd_priming) return -1;
    const IR::LocationDescriptor descriptor{key};
    if (rd_space->Get(descriptor)) return 0;
    rd_priming = true;
    try {
        rd_space->GetOrEmit(descriptor);
    } catch (...) {
        rd_priming = false;
        return -1;
    }
    rd_priming = false;
    return 1;
}
AddressSpace::AddressSpace(size_t code_cache_size)`);
edit('    const EmittedBlockInfo block_info = Emit(std::move(ir_block));',`    const EmittedBlockInfo block_info = Emit(std::move(ir_block));
    if (!rd_priming && code_cache_size == 2 * bank) {
        rd_space = this;
        rd_block_seen(descriptor.Value());
    }`);
fs.writeFileSync(path.join(dir,'address_space.cpp'),code,{flag:'wx'});
