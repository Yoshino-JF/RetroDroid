// Synchronous callbacks cannot schedule a different thread. A failed callback
// must never be mistaken for a legitimate value left in guest R0.
#[derive(Default)]
pub(crate) struct CallbackFrames {
    active: [u64; 8],
    serial: u64,
    pub(crate) jump_to: Option<u32>,
}

impl CallbackFrames {
    fn id(&self, depth: u32) -> u64 {
        if depth == 0 { 0 } else { self.active[depth as usize-1] }
    }
}

pub(crate) enum CallbackExit {
    Fault(String),
    Jump,
}

impl Emu {
    pub(crate) fn checked_callback(&mut self, func: u32, args: &[u32]) -> Result<(u32,u32),CallbackExit> {
        use CallbackExit::Fault;
        let frames = &mut self.hle.callback_frames;
        let slot = self.hle.callback_depth as usize;
        if slot >= frames.active.len() { return Err(Fault("guest callback nesting limit".into())); }
        frames.serial = frames.serial.wrapping_add(1);
        frames.active[slot] = frames.serial;
        self.hle.callback_depth += 1;
        self.cpu.clear_exclusive();
        let saved = self.cpu.clone();
        self.setup_call(func, args, RETURN_MAGIC);
        let status = self.run_slice(hle::thread::MAIN_SLICE);
        self.hle.callback_depth -= 1;
        self.hle.callback_frames.active[slot] = 0;
        // A longjmp may abandon several synchronous callbacks. Only the
        // matching parent may resume execution of the restored guest PC.
        if let Some(target) = self.hle.callback_frames.jump_to {
            if target == self.hle.callback_depth { self.hle.callback_frames.jump_to = None; }
            return Err(CallbackExit::Jump);
        }
        let result = match status {
            Stop::Return => Ok((self.cpu.r[0], self.cpu.r[1])),
            // A block or thunk can reach the return sentinel on its final
            // tick, before the dispatch loop gets to recognize Stop::Return.
            Stop::Budget if self.cpu.pc == RETURN_MAGIC => Ok((self.cpu.r[0], self.cpu.r[1])),
            Stop::Fault(reason) => Err(Fault(format!("guest callback fault: {reason}"))),
            Stop::Blocked => Err(Fault("guest callback blocked".into())),
            Stop::Budget => Err(Fault("guest callback instruction budget exhausted".into())),
        };
        self.cpu = saved;
        result
    }
}
