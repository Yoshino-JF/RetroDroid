//! Pure A32 imports. IDs 1..4 belong to RetroDroid string comparisons.
//! Select only operations matching the host conversion and memory policy.
pub(crate) fn allowed(kind:u32,extended:bool)->bool {
    extended || matches!(kind,5..=15 | 18..=23)
}

pub(crate) fn slot(name:&str)->Option<u32> {
    Some(match name {
        "__aeabi_fmul"=>5, "__aeabi_fadd"=>6, "__aeabi_fsub"=>7, "__aeabi_fdiv"=>8,
        "__aeabi_fcmpeq"=>9, "__aeabi_fcmpge"=>10, "__aeabi_fcmpgt"=>11,
        "__aeabi_fcmple"=>12, "__aeabi_fcmplt"=>13, "__aeabi_i2f"=>14, "__aeabi_ui2f"=>15,
        "__aeabi_f2iz"=>16, "__aeabi_idiv"=>17, "__aeabi_d2f"=>18,
        "__aeabi_f2d"=>19, "__aeabi_dmul"=>20,
        "memcpy"=>21, "memmove"=>22, "memset"=>23,
        "sqrtf"=>24, "sqrt"=>25, "fmin"=>26, "fmax"=>27,
        "__aeabi_idivmod"=>28, "__aeabi_uidivmod"=>29, "sin"=>30, "cos"=>31, "__aeabi_uidiv"=>32,
        _=>return None,
    })
}

#[no_mangle]
pub extern "C" fn rd_fast_scalar(kind:u32,a:u32,b:u32)->u32 {
    let (x,y)=(f32::from_bits(a),f32::from_bits(b));
    match kind {
        5=>(x*y).to_bits(), 6=>(x+y).to_bits(), 7=>(x-y).to_bits(), 8=>(x/y).to_bits(),
        9=>u32::from(x==y), 10=>u32::from(x>=y), 11=>u32::from(x>y),
        12=>u32::from(x<=y), 13=>u32::from(x<y),
        14=>(a as i32 as f32).to_bits(), 15=>(a as f32).to_bits(),
        16=>(x as i32) as u32,
        17=>if b==0 {0} else {(a as i32).wrapping_div(b as i32) as u32},
        32=>a.checked_div(b).unwrap_or(0),
        24=>x.sqrt().to_bits(),
        18=>(f64::from_bits(pair(a,b)) as f32).to_bits(),
        _=>unreachable!("checked by the slot binder"),
    }
}

fn pair(lo:u32,hi:u32)->u64 {lo as u64 | ((hi as u64)<<32)}

#[no_mangle]
pub extern "C" fn rd_fast_double(kind:u32,a:u32,b:u32,c:u32,d:u32)->u64 {
    match kind {
        28|29=>{
            if b==0 {return pair(0,a);}
            if kind==29 {return pair(a/b,a%b);}
            let (x,y)=(a as i32,b as i32);
            pair(x.wrapping_div(y) as u32,x.wrapping_rem(y) as u32)
        }
        30=>f64::from_bits(pair(a,b)).sin().to_bits(),
        31=>f64::from_bits(pair(a,b)).cos().to_bits(),
        25=>f64::from_bits(pair(a,b)).sqrt().to_bits(),
        26|27=>{
            let (x,y)=(f64::from_bits(pair(a,b)),f64::from_bits(pair(c,d)));
            if x==0. && y==0. {
                if kind==26 {x.to_bits()|y.to_bits()} else {x.to_bits()&y.to_bits()}
            } else if kind==26 {x.min(y).to_bits()} else {x.max(y).to_bits()}
        }
        19=>(f32::from_bits(a) as f64).to_bits(),
        20=>(f64::from_bits(pair(a,b))*f64::from_bits(pair(c,d))).to_bits(),
        _=>unreachable!("checked by the slot binder"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(name:&str,a:f32,b:f32)->u32 {
        rd_fast_scalar(slot(name).unwrap(),a.to_bits(),b.to_bits())
    }
    #[test]
    fn arithmetic() {
        assert_eq!(run("__aeabi_fmul",-0.,3.),(-0.0f32).to_bits());
        assert_eq!(run("__aeabi_fadd",2.5,-2.),0.5f32.to_bits());
        assert_eq!(run("__aeabi_fsub",0.,f32::from_bits(1)),0x80000001);
        assert_eq!(run("__aeabi_fdiv",1.,-0.),f32::NEG_INFINITY.to_bits());
    }
    #[test]
    fn ordered_comparisons() {
        for (op,expected) in [("eq",[0,1,0]),("ge",[0,1,1]),("gt",[0,0,1]),
                              ("le",[1,1,0]),("lt",[1,0,0])] {
            let name=format!("__aeabi_fcmp{op}");
            assert_eq!([f32::NEG_INFINITY,-0.,f32::INFINITY].map(|v|run(&name,v,0.)),expected);
            assert_eq!(run(&name,f32::NAN,1.),0);
            assert_eq!(run(&name,-1.,f32::NAN),0);
        }
    }
    #[test]
    fn conversions_and_fallback() {
        assert_eq!(rd_fast_scalar(slot("__aeabi_i2f").unwrap(),u32::MAX,0),(-1.0f32).to_bits());
        assert_eq!(rd_fast_scalar(slot("__aeabi_ui2f").unwrap(),u32::MAX,0),0x4f800000);
        assert_eq!(slot("__aeabi_idivmod"),Some(28));
        assert_eq!(slot("__aeabi_uidivmod"),Some(29));
        for op in ["__aeabi_dcmpun","__aeabi_fcmpun","__aeabi_cfcmple","strcmp"] {
            assert_eq!(slot(op),None);
        }
    }
    #[test]
    fn hud_and_division() {
        for (v,out) in [(f32::NAN,0),(-f32::NAN,0),(f32::INFINITY,i32::MAX),
                        (f32::NEG_INFINITY,i32::MIN),(-1.75,-1),(0.99,0)] {
            assert_eq!(run("__aeabi_f2iz",v,0.),out as u32);
        }
        for (a,b,out) in [(7,-2,-3),(-7,2,-3),(i32::MIN,-1,i32::MIN),(10,0,0)] {
            assert_eq!(rd_fast_scalar(slot("__aeabi_idiv").unwrap(),a as u32,b as u32),out as u32);
        }
    }
    #[test]
    fn double_register_order() {
        for v in [-0.0f32,1.75,-123.4,f32::from_bits(1),f32::INFINITY] {
            let n=rd_fast_double(slot("__aeabi_f2d").unwrap(),v.to_bits(),1,2,3);
            assert_eq!(n,(v as f64).to_bits());
            assert_eq!(rd_fast_scalar(slot("__aeabi_d2f").unwrap(),n as u32,(n>>32) as u32),v.to_bits());
        }
        let (a,b)=(1.2345678901f64,-5.6789123456f64);
        let (x,y)=(a.to_bits(),b.to_bits());
        assert_eq!(rd_fast_double(slot("__aeabi_dmul").unwrap(),x as u32,(x>>32) as u32,
                   y as u32,(y>>32) as u32),(a*b).to_bits());
    }
}

#[no_mangle]
pub unsafe extern "C" fn rd_fast_memory(ptr:*mut u8,size:u32,kind:u32,d:u32,s:u32,n:u32)->bool {
    // No alias masking or wrapping here. Delegate exceptional ranges to the host.
    if !(21..=23).contains(&kind) || n>size || d>size-n || (kind!=23 && s>size-n) {
        return false;
    }
    let dest=ptr.add(d as usize);
    if kind==23 {std::ptr::write_bytes(dest,s as u8,n as usize);}
    else {std::ptr::copy(ptr.add(s as usize),dest,n as usize);}
    true
}

#[test]
fn memory_matches_host() {
    for kind in 21..=23 {
        for n in 0..=32 {
            for d in 0..=32-n {
                for s in 0..=32-n {
                    let mut a=std::array::from_fn::<_,32,_>(|i|i as u8);
                    let mut b=a;
                    if kind==23 {b[d..d+n].fill(s as u8)} else {b.copy_within(s..s+n,d)}
                    assert!(unsafe{rd_fast_memory(a.as_mut_ptr(),32,kind,d as u32,s as u32,n as u32)});
                    assert_eq!(a,b);
                }
            }
        }
    }
    let mut a=[0;8];
    for (k,d,s,n) in [(21,7,0,2),(22,1,u32::MAX,1),(23,1,0,u32::MAX),(20,0,0,1)] {
        assert!(!unsafe{rd_fast_memory(a.as_mut_ptr(),8,k,d,s,n)});
    }
    assert_eq!(a,[0;8]);
}

#[test]
fn native_math_edges() {
    assert_eq!(rd_fast_scalar(24,9f32.to_bits(),0),3f32.to_bits());
    assert!(f32::from_bits(rd_fast_scalar(24,(-1f32).to_bits(),0)).is_nan());
    let op=|k,x:f64,y:f64|rd_fast_double(k,x.to_bits() as u32,(x.to_bits()>>32) as u32,y.to_bits() as u32,(y.to_bits()>>32) as u32);
    assert_eq!(op(25,4.,0.),2f64.to_bits());
    assert_eq!(op(26,0.,-0.),(-0f64).to_bits());
    assert_eq!(op(27,-0.,0.),0);
    assert_eq!(op(26,f64::NAN,7.),7f64.to_bits());
    assert_eq!(op(27,f64::NEG_INFINITY,-2.),(-2f64).to_bits());
}

#[test]
fn return_registers() {
    assert_eq!(rd_fast_scalar(32,u32::MAX,2),0x7fffffff);
    assert_eq!(rd_fast_scalar(32,u32::MAX,0),0);
    for kind in [28,29] {
        assert_eq!(rd_fast_double(kind,17,5,0,0),pair(3,2));
        assert_eq!(rd_fast_double(kind,17,0,0,0),pair(0,17));
    }
    assert_eq!(rd_fast_double(28,(-17i32) as u32,5,0,0),pair((-3i32) as u32,(-2i32) as u32));
    assert_eq!(rd_fast_double(28,0x80000000,u32::MAX,0,0),0x80000000);
    assert_eq!(rd_fast_double(30,0,0x80000000,0,0),(-0f64).to_bits());
    assert_eq!(rd_fast_double(31,0,0,0,0),1f64.to_bits());
}

#[test]
fn conservative_profile() {
    assert!(!allowed(slot("__aeabi_f2iz").unwrap(),false));
    assert!(allowed(slot("__aeabi_f2iz").unwrap(),true));
    assert!(slot("__aeabi_memset").is_none());
    assert!(allowed(slot("__aeabi_fmul").unwrap(),false));
    assert!(!allowed(slot("__aeabi_idiv").unwrap(),false));
}
