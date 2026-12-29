// Bottom-up merge of indices. Comparators receive addresses inside the real
// ARM array. Returning through a thunk propagates faults and scheduler yields.
struct SortFrame {
    base:u32, size:u32, cmp:u32, lr:u32, sp:u32,
    order:Vec<usize>, merged:Vec<usize>,
    width:usize, left:usize, right:usize, mid:usize, end:usize,
}

pub(super) fn dt_qsort(e:&mut Emu)->Flow {
    let (base,count,size,cmp)=(e.arg(0),e.arg(1),e.arg(2),e.arg(3));
    if count<2 {return Flow::Ret;}
    let bytes=count as u64*size as u64;
    let cur=e.hle.threads.cur;
    if count>65536 || size==0 || bytes>8<<20 || base<4096 ||
        base as u64+bytes>GUEST_SIZE as u64 || !(THUNK_BASE..GUEST_SIZE as u32).contains(&cmp) ||
        cmp&3==2 || e.hle.threads.list[cur].sorts.len()>=8 {
        return Flow::Fault("invalid or oversized qsort".into());
    }
    sort_step(e,SortFrame{base,size,cmp,lr:e.cpu.r[14],sp:e.cpu.r[13],
        order:(0..count as usize).collect(),merged:Vec::with_capacity(count as usize),
        width:1,left:0,right:1,mid:1,end:2})
}

fn sort_step(e:&mut Emu,mut f:SortFrame)->Flow {
    let n=f.order.len();
    loop {
        if f.left<f.mid && f.right<f.end {
            let finish=e.hle.thunk_fn("$dt.sort_return",sort_return);
            let a=f.base+f.size*f.order[f.left] as u32;
            let b=f.base+f.size*f.order[f.right] as u32;
            e.setup_call(f.cmp,&[a,b],finish);
            e.hle.threads.list[e.hle.threads.cur].sorts.push(f);
            return Flow::Jump;
        }
        f.merged.extend_from_slice(&f.order[f.left..f.mid]);
        f.merged.extend_from_slice(&f.order[f.right..f.end]);
        if f.end==n {
            std::mem::swap(&mut f.order,&mut f.merged);
            f.merged.clear();
            f.width*=2;
            if f.width>=n {
                let mut bytes=Vec::with_capacity(n*f.size as usize);
                for idx in f.order {
                    bytes.extend_from_slice(e.mem.slice(f.base+f.size*idx as u32,f.size as usize));
                }
                e.mem.write_bytes(f.base,&bytes);
                return Flow::Ret;
            }
            f.end=0;
        }
        f.left=f.end;
        f.mid=(f.left+f.width).min(n);
        f.right=f.mid;
        f.end=(f.mid+f.width).min(n);
    }
}

fn sort_return(e:&mut Emu)->Flow {
    let Some(mut f)=e.hle.threads.list[e.hle.threads.cur].sorts.pop() else {
        return Flow::Fault("unexpected qsort return".into());
    };
    e.cpu.r[14]=f.lr;
    e.cpu.r[13]=f.sp;
    let i=if e.cpu.r[0] as i32<=0 {let i=f.left; f.left+=1; i}
          else {let i=f.right; f.right+=1; i};
    f.merged.push(f.order[i]);
    sort_step(e,f)
}
