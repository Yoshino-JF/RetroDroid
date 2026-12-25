// Probe/test only. Disjoint payload intervals, independent of user-writable
// guest headers. A released interval is history, not proof of object identity.
#[derive(Clone, Copy)]
struct Payload {
    serial:u64,
    end: u32,
    requested_end: Option<u32>,
    born: (u32,u32),
}

#[derive(Default)]
struct FieldIndex {
    next_serial:u64,
    spans: BTreeMap<u32, Payload>,
    incomplete: bool,
    epoch: (u32,u32),
}

impl FieldIndex {
    fn allocate(&mut self, p: u32, size: u32, cap: u32) {
        if self.incomplete { return }
        let Some(end) = p.checked_add(cap) else { self.incomplete = true; return };
        if p < HDR || cap == 0 || size > cap || self.spans.len() >= 262144 {
            self.incomplete = true;
            return
        }
        // Reuse can split several adjacent freed intervals. A new header
        // must never be reported as part of the previous freed payload.
        let header = p - HDR;
        while let Some((&start, &old)) = self.spans.range(..end).next_back() {
            if old.end <= header { break }
            if old.requested_end.is_some() {
                self.incomplete = true;
                return
            }
            self.spans.remove(&start);
            if old.end > end { self.spans.insert(end, old); }
            if start < header {
                self.spans.insert(start, Payload { end: header, ..old });
                break
            }
        }
        let Some(serial)=self.next_serial.checked_add(1) else{self.incomplete=true;return};
        self.next_serial=serial;
        self.spans.insert(p, Payload { serial,end, requested_end: Some(p + size), born:self.epoch });
    }

    fn update(&mut self, p: u32, cap: u32, size: Option<u32>) {
        if self.incomplete { return }
        if let Some(old) = self.spans.get_mut(&p) {
            if old.requested_end.is_some() && p.checked_add(cap) == Some(old.end)
                && size.unwrap_or_default() <= cap {
                old.requested_end = size.map(|n| p + n);
                return
            }
        }
        self.incomplete = true;
    }
}

impl Heap {
    // Relative positions are private to the observation window. A fresh
    // allocation at an identical address always has a new serial.
    pub(crate) fn indexed_position(&self,addr:u32)->Option<(u64,u32,u32)> {
        self.payload_position(addr,4)
    }

    pub(crate) fn payload_position(&self,addr:u32,width:u32)->Option<(u64,u32,u32)> {
        if self.fields.incomplete || width==0 {return None}
        let (&base,span)=self.fields.spans.range(..=addr).next_back()?;
        let end=span.requested_end?;
        if addr.checked_add(width)?>end {return None}
        Some((span.serial,addr-base,end-base))
    }

    // Resolve only the captured identities in one pass. A same-address
    // replacement never inherits the old serial. Realloc may change size.
    pub(crate) fn current_sizes(&self,ids:&mut BTreeMap<u64,Option<u32>>)->bool {
        if self.fields.incomplete {return false}
        for value in ids.values_mut() {*value=None}
        for (&p,s) in &self.fields.spans {
            if let Some(end)=s.requested_end {
                if let Some(size)=ids.get_mut(&s.serial) {*size=Some(end-p)}
            }
        }
        true
    }

    // Only queried on a fault. Reject freed, replaced and resized spans.
    pub(crate) fn same_payload(&self,serial:u64,size:u32)->Option<u32> {
        if self.fields.incomplete {return None}
        self.fields.spans.iter().find_map(|(&p,s)|
            (s.serial==serial && s.requested_end==p.checked_add(size) && s.requested_end.is_some()).then_some(p))
    }

    pub(crate) fn mark_epoch(&mut self, activity:u32, frame:u32) {
        self.fields.epoch=(activity,frame);
    }

    pub(crate) fn field_epoch(&self, addr:u32, width:u32) -> Option<(u32,u32)> {
        if self.field_state(addr,width)!="live" {return None}
        Some(self.fields.spans.range(..=addr).next_back()?.1.born)
    }

    pub(crate) fn field_state(&self, addr: u32, width: u32) -> &'static str {
        if width == 0 { return "unknown" }
        if self.fields.incomplete { return "incomplete" }
        let Some((_, span)) = self.fields.spans.range(..=addr).next_back() else { return "unknown" };
        if addr >= span.end { return "unknown" }
        let Some(stop) = addr.checked_add(width) else { return "crossing" };
        if stop > span.end { return "crossing" }
        match span.requested_end {
            None => "freed",
            Some(limit) if stop <= limit => "live",
            Some(limit) if addr >= limit => "padding",
            _ => "crossing",
        }
    }
}
