use anyhow::{ensure, Result};
use std::{
    ffi::c_void,
    ptr::null_mut,
    time::{Duration, Instant},
};
type Handle = *mut c_void;
#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(sa: *mut c_void, initial: i32, name: *const u16) -> Handle;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn ReleaseMutex(h: Handle) -> i32;
    fn CloseHandle(h: Handle) -> i32;
}
pub struct Budget {
    handles: Vec<Handle>,
}
impl Drop for Budget {
    fn drop(&mut self) {
        for &h in &self.handles {
            unsafe {
                ReleaseMutex(h);
                CloseHandle(h);
            }
        }
    }
}
impl Budget {
    pub fn acquire(limit: usize) -> Result<Self> {
        let logical = std::thread::available_parallelism()?.get();
        let total = logical.min(32);
        let cap = std::env::var("AM_THREADS")
            .ok()
            .and_then(|x| x.parse::<usize>().ok())
            .unwrap_or(total.div_ceil(2))
            .clamp(1, total.min(8))
            .min(limit.clamp(1, 8));
        let started = Instant::now();
        loop {
            let mut slots = Budget { handles: vec![] };
            for i in 0..total {
                let name: Vec<u16> = format!("Local\\AlphaMatting_cpu_v1_{i}")
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                unsafe {
                    let h = CreateMutexW(null_mut(), 0, name.as_ptr());
                    ensure!(!h.is_null(), "cannot initialize CPU budget");
                    match WaitForSingleObject(h, 0) {
                        0 | 128 => slots.handles.push(h),
                        258 => {
                            CloseHandle(h);
                        }
                        _ => {
                            CloseHandle(h);
                            anyhow::bail!("CPU budget failed")
                        }
                    }
                }
                if slots.handles.len() == cap {
                    break;
                }
            }
            if !slots.handles.is_empty() {
                let threads = slots.handles.len();
                rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build_global()?;
                eprintln!(
                    "cpu_threads={threads} logical={logical} queue_ms={}",
                    started.elapsed().as_millis()
                );
                return Ok(slots);
            }
            ensure!(
                started.elapsed() < Duration::from_secs(300),
                "CPU queue timeout"
            );
            std::thread::sleep(Duration::from_millis(40));
        }
    }
}
