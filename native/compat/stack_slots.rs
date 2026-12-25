// Slice-local stack metadata for the offline interpreter. Never copy guest
// data. The mask maps each four-byte slot to its saved register in ARM order.
const SAVES:usize=64;
const SP_BIT:u16=1<<13;
const LR_BIT:u16=1<<14;
const PC_BIT:u16=1<<15;

#[derive(Clone,Copy,Default)]
pub(crate) struct StackRead {
    pub(crate) inside:bool,
    pub(crate) saved_at:(u64,usize),
    matched:u16,
    dirty:u16,
    exposed:u16,
}

impl StackRead {
    pub(crate) fn classify(&self,reg:u8)->&'static str {
        let bit=1u16<<reg;
        if self.matched&bit==0 || self.exposed&bit!=0 {"unconfirmed"}
        else if self.dirty&bit!=0 {"overwritten"}
        else {"paired"}
    }
}

struct Save {
    start:u32,
    end:u32,
    read:StackRead,
}

#[derive(Default)]
struct StackSlots(std::collections::VecDeque<Save>);

fn stack_range(start:u32,list:u16)->Option<u32> {
    let end=start.checked_add(list.count_ones()*4)?;
    (start>=STACK_BASE && end<=STACK_END && start%4==0 && list!=0).then_some(end)
}

impl StackSlots {
    // Entries descend in address order. A reused or abandoned slot cannot
    // match a later pop simply because it had the same layout.
    fn discard_below(&mut self,end:u32) {
        while self.0.back().is_some_and(|s|s.start<end) {self.0.pop_back();}
    }

    fn pushed(&mut self,start:u32,list:u16,saved_at:(u64,usize)) {
        let Some(end)=stack_range(start,list) else {self.0.clear();return};
        self.discard_below(end);
        if list&(SP_BIT|LR_BIT|PC_BIT)!=LR_BIT {return}
        if self.0.len()==SAVES {self.0.pop_front();}
        self.0.push_back(Save{start,end,read:StackRead{
            inside:true,matched:list,saved_at,..Default::default()
        }});
    }

    fn read(&mut self,start:u32,list:u16,increment_after:bool,wb:bool)->StackRead {
        let Some(end)=stack_range(start,list) else {
            if wb {self.0.clear()}
            return StackRead::default()
        };
        let mut result=StackRead{inside:true,..Default::default()};
        if wb && increment_after {
            self.discard_below(start);
            if let Some(s)=self.0.back() {
                if s.start==start && s.end==end && list&(SP_BIT|LR_BIT|PC_BIT)==PC_BIT
                    && (list^PC_BIT)==(s.read.matched^LR_BIT) {
                    result=s.read;
                }
            }
            self.discard_below(end);
        }else if wb {self.0.clear()}
        result
    }

    #[inline]
    fn written(&mut self,start:usize,len:usize,exposed:bool) {
        let end=start.saturating_add(len);
        if len==0 || end<=STACK_BASE as usize || start>=STACK_END as usize {return}
        for save in self.0.iter_mut().rev() {
            if end<=save.start as usize {break}
            if start>=save.end as usize {continue}
            let mut slot=save.start as usize;
            let mut bits=save.read.matched;
            while bits!=0 && slot<end {
                let bit=bits & bits.wrapping_neg();
                if start<slot+4 {
                    if exposed {save.read.exposed|=bit}
                    else {save.read.dirty|=bit}
                }
                bits^=bit;
                slot+=4;
            }
        }
    }
}

impl Memory {
    pub(crate) fn note_stack_save(&mut self,start:u32,list:u16,pos:impl FnOnce()->usize) {
        if let Some(w)=&mut self.writes {w.stack.pushed(start,list,(w.block,pos()))}
    }
}
