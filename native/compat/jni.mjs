// Name lookup only. Never execute code, infer signatures from proximity, or
// treat a matching suffix from another channel as a Java declaration.
export function declarations(dump, dex) {
    const methods = [];
    const pattern = /^\s*#\d+\s+:\s+\(in L([^;\r\n]+);\)\r?\n\s*name\s*:\s*'([^'\r\n]+)'\r?\n\s*type\s*:\s*'(\([^'\r\n]*\)[^'\r\n]+)'\r?\n\s*access\s*:\s*0x([0-9a-f]+)\s+\(([^)\r\n]*)\)/gmi;
    for (const [, cls, name, descriptor, flags] of dump.matchAll(pattern)) {
        const bits = parseInt(flags,16);
        if (bits & 0x100) methods.push({dex, cls, name, descriptor, static: !!(bits & 8)});
    }
    const nativeCount = (dump.match(/^\s*access\s*:\s*0x[\da-f]+\s+\([^)\n]*\bNATIVE\b/gmi) || []).length;
    if (nativeCount !== methods.length || !/Class descriptor\s*:/.test(dump)) {
        throw Error('Unsupported dexdump layout in ' + dex);
    }
    return methods;
}

function encode(input) {
    // JNI names escape each UTF-16 code unit separately.
    const special = {'/':'_', '_':'_1', ';':'_2', '[':'_3'};
    return input.replace(/[^a-zA-Z0-9]/g, c => special[c] ?? '_0'+c.charCodeAt(0).toString(16).padStart(4,'0'));
}

export function matchJni(methods, libraries) {
    const symbols = new Map();
    for (const {path, jni} of libraries) {
        for (const name of jni) {
            if (!name.startsWith('Java_')) continue;
            if (!symbols.has(name)) symbols.set(name, []);
            symbols.get(name).push(path);
        }
    }
    const counts = new Map();
    const candidates = methods.map(method => {
        const short = 'Java_' + encode(method.cls) + '_' + encode(method.name);
        const args = method.descriptor.slice(1, method.descriptor.indexOf(')'));
        counts.set(short, (counts.get(short) || 0) + 1);
        return {method, short, long:short+'__'+encode(args)};
    });
    const used = new Set();
    const rows = candidates.map(({method,short,long}) => {
        const symbol = symbols.has(short) ? short : symbols.has(long) ? long : null;
        const owners = symbols.get(symbol) ?? [];
        if (symbol) used.add(symbol);
        const status = !symbol ? 'unresolved' : owners.length > 1 ||
            (symbol === short && counts.get(short) > 1) ? 'ambiguous' : 'name-match';
        return {...method, symbol, owners, status};
    });
    return {declared: rows.length, matched: rows.filter(r=>r.status==='name-match').length,
        ambiguous: rows.filter(r=>r.status==='ambiguous').length,
        unmatchedExports:[...symbols.keys()].filter(s=>!used.has(s)), rows};
}
