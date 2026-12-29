// Desktop Lab only. Test real FMOD writes against the device-sized queue.
// The temporary file contains consumed samples, never synthetic silence.
use std::ffi::c_void;
use std::fs::File;
use std::io::{self, Write};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering}};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

extern "C" {
    fn dt_pcm_new() -> *mut c_void;
    fn dt_pcm_delete(q: *mut c_void);
    fn dt_pcm_push(q: *mut c_void, bytes: *const u8) -> bool;
    fn dt_pcm_render(q: *mut c_void, dst: *mut i16, frames: u32, paused: bool) -> u32;
}

struct Shared {
    #[cfg(dt_session_capture)]
    frame: std::sync::atomic::AtomicU32,
    #[cfg(dt_session_capture)]
    pause: AtomicBool,
    #[cfg(dt_session_capture)]
    acknowledged: AtomicBool,
    q: *mut c_void,
    writer: Mutex<()>,
    done: AtomicBool,
    retries: AtomicU64,
}
// Producer handles serialize submissions. Only the reader calls render.
// The last Arc frees the native queue following the last access.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}
impl Drop for Shared {
    fn drop(&mut self) { unsafe { dt_pcm_delete(self.q) } }
}

pub(super) struct PcmSink {
    state: Arc<Shared>,
    reader: Option<JoinHandle<io::Result<u64>>>,
}

fn consume(s: &Shared, mut file: File) -> io::Result<u64> {
    const FRAMES: usize = 240;
    let mut buf = [0i16; FRAMES * 2];
    let (mut total, mut calls, mut padded, mut drained) = (0u64, 0u64, 0u64, 0u64);
    let mut deadline = Instant::now();
    #[cfg(dt_session_capture)]
    let mut stages = [(0u64, 0u64); 6];
    #[cfg(dt_session_capture)]
    let mut frozen: Option<(u64, u64, Instant)> = None;
    loop {
        let draining = s.done.load(Ordering::Acquire);
        #[cfg(dt_session_capture)]
        let paused = !draining && s.pause.load(Ordering::Acquire);
        #[cfg(not(dt_session_capture))]
        let paused = false;
        let n = unsafe { dt_pcm_render(s.q, buf.as_mut_ptr(), FRAMES as u32, paused) } as usize;
        if n > FRAMES || buf[n*2..].iter().any(|&v| v != 0) {
            return Err(io::Error::other("invalid render count or silence"));
        }
        #[cfg(dt_session_capture)]
        {
            if paused {
                if n != 0 { return Err(io::Error::other("consumed PCM while paused")); }
                frozen.get_or_insert_with(|| (total, 0, Instant::now())).1 += 1;
            } else if let Some((at, count, start)) = frozen.take() {
                if at != total { return Err(io::Error::other("PCM cursor moved while paused")); }
                eprintln!("PCMHOLD index={} cursor={at} calls={count} us={} closing={draining}",
                          s.frame.load(Ordering::Relaxed), start.elapsed().as_micros());
            }
            s.acknowledged.store(paused, Ordering::Release);
        }
        if draining && n == 0 { break; }
        if n != 0 {
            let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), n*4) };
            file.write_all(bytes)?;
            total += n as u64;
        }
        if draining {
            drained += n as u64;
            continue;
        }
        if total > 0 && !paused {
            calls += 1;
            padded += (FRAMES - n) as u64;
            // Label the active host step, not the source of buffered samples.
            #[cfg(dt_session_capture)]
            {
                let slot = match s.frame.load(Ordering::Relaxed) {
                    0..=60 => 0, 61..=180 => 1, 181..=320 => 2, 321..=588 => 3,
                    589..=667 => 4, _ => 5,
                };
                stages[slot].0 += 1;
                stages[slot].1 += (FRAMES - n) as u64;
            }
        }
        deadline += Duration::from_millis(10);
        let now = Instant::now();
        if deadline > now { thread::sleep(deadline - now); } else { deadline = now; }
    }
    file.flush()?;
    #[cfg(dt_session_capture)]
    for (name, (requests, zeros)) in ["startup","load","heal","move","fire","tail"].into_iter().zip(stages) {
        eprintln!("PCMSTAGE name={name} calls={requests} padded={zeros}");
    }
    eprintln!("PCMQUEUE frames={total} calls={calls} padded={padded} drained={drained} retries={}", s.retries.load(Ordering::Relaxed));
    Ok(total)
}

impl PcmSink {
    // Only the owner can enter here, between guest steps. Wait for the reader
    // to observe the transition, never for another guest block.
    #[cfg(dt_session_capture)]
    pub(super) fn paused(&self) -> bool { self.state.pause.load(Ordering::Acquire) }
    #[cfg(dt_session_capture)]
    pub(super) fn set_paused(&self, value: bool) -> Result<(), String> {
        let s = &self.state;
        if s.pause.swap(value, Ordering::AcqRel) == value { return Err("duplicate PCM state".into()); }
        let start = Instant::now();
        while s.acknowledged.load(Ordering::Acquire) != value {
            if s.done.load(Ordering::Acquire) || start.elapsed() > Duration::from_secs(2) {
                return Err("PCM callback failed to acknowledge".into());
            }
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
    #[cfg(dt_session_capture)]
    pub(super) fn mark_frame(&self, frame: u32) {
        self.state.frame.store(frame, Ordering::Relaxed);
    }
    pub(super) fn start(file: File) -> io::Result<Self> {
        let q = unsafe { dt_pcm_new() };
        if q.is_null() { return Err(io::Error::other("queue allocation failed")); }
        let state = Arc::new(Shared {
            #[cfg(dt_session_capture)]
            frame: std::sync::atomic::AtomicU32::new(0),
            #[cfg(dt_session_capture)]
            pause: AtomicBool::new(false),
            #[cfg(dt_session_capture)]
            acknowledged: AtomicBool::new(false),
            q, writer: Mutex::new(()), done: AtomicBool::new(false), retries: AtomicU64::new(0),
        });
        let s = state.clone();
        let reader = thread::Builder::new().name("dt-pcm".into()).spawn(move || {
            let result = consume(&s, file);
            s.done.store(true, Ordering::Release);
            result
        })?;
        Ok(Self { state, reader: Some(reader) })
    }
    pub(super) fn try_clone(&self) -> io::Result<Self> {
        Ok(Self { state: self.state.clone(), reader: None })
    }
    pub(super) fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() != 2048 { return Err(io::Error::other("unexpected FMOD block")); }
        let s = &self.state;
        let _writer = s.writer.lock().unwrap();
        let start = Instant::now();
        while !s.done.load(Ordering::Acquire) {
            if unsafe { dt_pcm_push(s.q, bytes.as_ptr()) } { return Ok(()); }
            if start.elapsed() > Duration::from_secs(5) { return Err(io::Error::other("PCM full timeout")); }
            s.retries.fetch_add(1, Ordering::Relaxed);
            thread::sleep(Duration::from_millis(1));
        }
        Err(io::Error::other("PCM reader stopped"))
    }
    fn stop(&self) {
        let _writer = self.state.writer.lock().unwrap();
        self.state.done.store(true, Ordering::Release);
    }
    pub(super) fn finish(&mut self, expected: u64) -> io::Result<()> {
        let reader = self.reader.take().ok_or_else(|| io::Error::other("missing reader"))?;
        self.stop();
        let frames = reader.join().map_err(|_| io::Error::other("reader panic"))??;
        if frames != expected { return Err(io::Error::other(format!("captured {frames} expected {expected}"))); }
        Ok(())
    }
}
impl Drop for PcmSink {
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take() {
            self.stop();
            let _ = reader.join();
        }
    }
}
