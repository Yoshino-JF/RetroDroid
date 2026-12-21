//! Keep pure AAPCS quotient helpers inside the JIT. Functions returning
//! remainders, 64-bit operations and the interpreter retain the normal HLE.
use crate::mem::{Memory, LIB_BASE, THREAD_EXIT_MAGIC, RETURN_MAGIC};

// The guest layout reserves this gap between scheduler sentinels and the ELF.
// Only the last 16 bytes of the gap become part of the JIT code interval.
pub const BASE:u32=LIB_BASE-16;
const _:()=assert!(BASE>THREAD_EXIT_MAGIC && BASE>RETURN_MAGIC && BASE%4==0);
const BX_LR:u32=0xe12fff1e;
const CODE:[u32;4]=[
    0xe710f110, BX_LR, // sdiv r0,r0,r1 ; bx lr
    0xe730f110, BX_LR, // udiv r0,r0,r1 ; bx lr
];

pub fn resolve(name:&str)->Option<u32>{
    match name{
        "__aeabi_idiv"=>Some(BASE),
        "__aeabi_uidiv"=>Some(BASE+8),
        _=>None,
    }
}
pub fn install(mem:&mut Memory){
    for (i,op) in CODE.iter().enumerate(){mem.w32(BASE+4*i as u32,*op);}
}
