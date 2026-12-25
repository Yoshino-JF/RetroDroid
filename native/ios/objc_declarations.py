"""Extract the closed host contract from Clang's JSON AST of a local .m fixture."""
from objc_slots import Site, identifier, require

TYPES={'int':'i','double':'d','void *':'p','const Frame *':'p'}


def members(node):
    return node.get('inner',[])


def only(node,kind):
    children=members(node)
    require(len(children)==1 and children[0]['kind']==kind,'expected one '+kind)
    return children[0]


def parameters(node):
    return tuple(p['type']['qualType'] for p in members(node) if p['kind']=='ParmVarDecl')


def extract(tree, receiver):
    """No implicit casts, class sends, variadics, categories or protocol lookup.

    A single declaration-only Optional group is accepted for negative tests.
    Single-expression sites and their generated object code are checked separately.
    """
    identifier(receiver)
    declarations={}
    optional=set()
    hierarchy=[]
    wrappers=[]
    for node in members(tree):
        if node.get('isImplicit'):
            continue
        kind=node['kind']
        if kind=='FunctionDecl' and any(c['kind']=='CompoundStmt' for c in members(node)):
            wrappers.append(node)
        if kind not in ('ObjCInterfaceDecl','ObjCCategoryDecl'):
            continue
        name=node['name']
        group=kind=='ObjCCategoryDecl'
        if group:
            require(name=='Optional' and node['interface']['name']==receiver,'unsupported category')
        names=[]
        for method in members(node):
            require(method['kind']=='ObjCMethodDecl' and method.get('instance') and
                    not method.get('variadic'),'unsupported method kind')
            selector=method['name']
            result=method['returnType']['qualType']
            args=parameters(method)
            require(result in ('int','double') and all(t in TYPES for t in args),'unsupported type')
            require(selector not in names and selector not in optional,'duplicate declaration')
            require(not group or selector not in declarations,'ambiguous optional method')
            require(declarations.setdefault(selector,(result,args))==(result,args),'override type mismatch')
            if group:
                optional.add(selector)
            names.append(selector)
        if not group:
            hierarchy.append((name,node.get('super',{}).get('name'),names))
    sites={}
    prototypes=[]
    for fn in wrappers:
        symbol=fn['name']
        identifier(symbol)
        require(symbol.startswith('rd_') and not fn.get('variadic'),'unexpected wrapper')
        body=members(fn)[-1]
        require(body['kind']=='CompoundStmt','missing body')
        send=only(only(body,'ReturnStmt'),'ObjCMessageExpr')
        selector=send['selector']
        require(selector in declarations and selector not in sites and
                send.get('receiverKind')=='instance','unsupported send')
        result,args=declarations[selector]
        expected=(receiver+' *',)+args
        require(parameters(fn)==expected and send['type']['qualType']==result and
                fn['type']['qualType'].startswith(result+' ('),'wrapper type mismatch')
        params=[p for p in members(fn) if p['kind']=='ParmVarDecl']
        require(len(members(send))==len(params),'argument count')
        for expr,param in zip(members(send),params):
            require(expr['kind']=='ImplicitCastExpr' and expr.get('castKind')=='LValueToRValue'
                    and only(expr,'DeclRefExpr')['referencedDecl']['id']==param['id'],
                    'expected pass-through arguments')
        sites[selector]=Site(symbol,selector,''.join(TYPES[t] for t in args),
                             TYPES[result],selector in optional)
        prototypes.append(f'{result} {symbol}({", ".join(expected)});')
    require(set(sites)==set(declarations),'uncovered declaration')
    classes=[]
    for name,parent,selectors in hierarchy:
        identifier(name)
        bindings={}
        for selector in selectors:
            imp=f'imp_{name}_{sites[selector].symbol[3:]}'
            result,args=declarations[selector]
            types=(receiver+' *','U32')+args
            prototypes.append(f'{result} {imp}({", ".join(types)});')
            bindings[selector]=imp
        classes.append((name,parent,bindings))
    return tuple(sites.values()),classes,'\n'.join(prototypes)+'\n'
