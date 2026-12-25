"""Build immutable selector slots for a known set of local Objective-C call sites.

This is a closed-world model. A selector ID is private to this build, never a
pointer into an Objective-C runtime. No dynamic registration or message forwarding.
"""
from dataclasses import dataclass
import re


@dataclass(frozen=True)
class Site:
    symbol: str
    selector: str
    args: str                 # only p(ointer), i(nt) and d(ouble)
    result: str = 'i'
    optional: bool = False


def require(test, reason):
    if not test:
        raise ValueError(reason)


def identifier(s):
    require(re.fullmatch(r'[a-zA-Z_]\w*', s, re.ASCII), 'invalid symbol')


def resolve(sites, classes):
    """Return parent-first tables. Missing or conflicting signatures fail at build time."""
    require(0 < len(sites) <= 4095, 'selector budget')
    by_name = {}
    for site in sites:
        identifier(site.symbol)
        require(site.selector not in by_name, 'duplicate selector')
        require(site.selector.count(':') == len(site.args), 'selector arity')
        require(site.args in ('', 'p', 'pp', 'ddi') and site.result in ('i','d'), 'unsupported ABI')
        require(not site.optional or site.result == 'i', 'optional diagnostics require int')
        by_name[site.selector] = site
    require(len({s.symbol for s in sites}) == len(sites), 'duplicate entry')
    tables = {}
    signatures = {}
    for name, parent, methods in classes:
        identifier(name)
        require(name not in tables, 'duplicate class')
        require(parent is None or parent in tables, 'unknown or cyclic parent')
        table = dict(tables[parent]) if parent else {}
        for selector, imp in methods.items():
            identifier(imp)
            require(selector in by_name, 'unknown method')
            site = by_name[selector]
            signature = (site.result, site.args)
            require(signatures.setdefault(imp,signature) == signature, 'conflicting implementation ABI')
            table[selector] = imp
        tables[name] = table
    require(tables, 'no classes')
    return tables


def emit(sites, tables, concrete):
    """Emit AAPCS64 tail calls. The regular linker resolves signed table offsets."""
    require(concrete and set(concrete).issubset(tables), 'unknown concrete class')
    require(len(set(concrete))==len(concrete), 'duplicate concrete class')
    # The receiver set is closed for the lifetime of this build. Only retain
    # table entries where a change of receiver can change the chosen target.
    fixed, slots = {}, {}
    for site in sites:
        choices = {tables[name].get(site.selector) for name in concrete}
        require(None not in choices or site.optional, 'required method missing: '+site.selector)
        if len(choices)==1:
            fixed[site.selector] = choices.pop() or '.Lrd_unbound'
        else:
            slots[site.selector] = 4*len(slots)
    asm = ['.section .rodata.rd_slots,"a",%progbits', '.p2align 2']
    header = ['#pragma once', '#define RD_UNBOUND (-700)']
    for name in concrete:
        symbol = 'rd_slots_'+name
        # Match the assembly visibility so C takes a PC-relative address even
        # when the linker cannot relax two non-adjacent GOT instructions.
        header.append(f'extern const int {symbol}[] __attribute__((visibility("hidden")));')
        asm += [f'.hidden {symbol}', f'.global {symbol}', f'{symbol}:']
        if not slots:
            asm.append('.word 0')  # Keep class identities distinct.
        for selector in slots:
            target = tables[name].get(selector) or '.Lrd_unbound'
            asm.append(f'.word {target} - {symbol}')
        asm.append(f'.size {symbol}, .-{symbol}')
    asm += ['.section .text.rd_send,"ax",%progbits', '.p2align 2']
    for i,site in enumerate(sites):
        header.append(f'#define SEL_{site.symbol} {i+1}u')
        asm += [f'.hidden {site.symbol}', f'.global {site.symbol}',
                f'.type {site.symbol}, %function', f'{site.symbol}:']
        # x0 = receiver, x1 = private _cmd. FP arguments already reside in v0/v1.
        # Only full-width pointers or one 32-bit bias move. Never touch x18 or SP.
        if site.args == 'pp':
            asm.append('mov x3, x2')
        if site.args:
            asm.append('mov x2, x1')
        asm.append('cbz x0, .Lrd_nil')
        if site.selector in fixed:
            asm += [f'mov w1, #{i+1}', f'b {fixed[site.selector]}']
        else:
            offset=slots[site.selector]
            asm += ['ldr x9, [x0]', f'ldrsw x10, [x9, #{offset}]',
                    f'mov w1, #{i+1}', 'add x10, x9, x10', 'br x10']
        asm.append(f'.size {site.symbol}, .-{site.symbol}')
    asm += ['.Lrd_nil:', 'fmov d0, xzr', 'ret', '.Lrd_unbound:',
            'mov w0, #-700', 'ret', '.section .note.GNU-stack,"",%progbits']
    return '\n'.join(asm)+'\n', '\n'.join(header)+'\n'
