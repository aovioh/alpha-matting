use super::*;
#[repr(C)]
#[derive(Default)]
struct Memory {
    length: u32,
    load: u32,
    total: u64,
    available: u64,
    other: [u64; 5],
}
#[link(name = "kernel32")]
extern "system" {
    fn GlobalMemoryStatusEx(m: *mut Memory) -> i32;
    fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
}
fn sample() -> Result<(u64, u64)> {
    let (mut i, mut k, mut u) = (0, 0, 0);
    ensure!(
        unsafe { GetSystemTimes(&mut i, &mut k, &mut u) } != 0,
        "CPU sample unavailable"
    );
    Ok((i, k + u))
}
fn plan(pending: usize, host: usize, logical: usize, idle: f64, free: u64, each: u64) -> V {
    let available = ((logical.min(32) as f64 * idle).round() as usize).min(32);
    let cpu = available.div_ceil(4);
    let memory = free.saturating_sub(1024) / each;
    let hardware = cpu.min(memory as usize);
    let n = 8.min(pending).min(host).min(hardware);
    let threads = if n == 0 {
        0
    } else {
        (available / n).clamp(1, 8)
    };
    json!({"pending":pending,"host_slots":host,"logical":logical,"cpu_busy_percent":((1.-idle)*100.).round(),"available_mib":free,"per_job_mib":each,"hardware":hardware,"subagents":n,"threads_per_process":threads,"waiting":pending-n})
}
pub fn live(pending: usize, host: usize, pixels: u64) -> Result<V> {
    let (i, t) = sample()?;
    std::thread::sleep(std::time::Duration::from_millis(250));
    let (j, u) = sample()?;
    ensure!(u > t && j >= i, "retry CPU measurement");
    let mut m = Memory::default();
    m.length = std::mem::size_of::<Memory>() as u32;
    ensure!(
        unsafe { GlobalMemoryStatusEx(&mut m) } != 0,
        "memory unavailable"
    );
    let each = 1280.max(640 + pixels.saturating_mul(96).div_ceil(1048576));
    Ok(plan(
        pending,
        host,
        std::thread::available_parallelism()?.get(),
        ((j - i) as f64 / (u - t) as f64).min(1.),
        m.available / 1048576,
        each,
    ))
}
pub fn schedule(a: &[String]) -> Result<V> {
    ensure!(a.len() >= 4, "schedule MANIFEST FREE_HOST_SLOTS ID ...");
    let m = load(Path::new(&a[1]))?;
    let host = a[2].parse::<usize>()?;
    let mut seen = std::collections::HashSet::new();
    let mut pixels = 0;
    let mut jobs = vec![];
    for id in &a[3..] {
        ensure!(seen.insert(id), "duplicate ID");
        let j = Job::get(Path::new(
            m["jobs"][id]["run"].as_str().context("unknown job")?,
        ))?;
        j.verify()?;
        ensure!(j.state["revision"] == 0, "only pending tasks");
        let s = &j.state["brief"]["size"];
        pixels = pixels.max(s[0].as_u64().unwrap_or(0) * s[1].as_u64().unwrap_or(0));
        jobs.push(j);
    }
    let mut v = live(jobs.len(), host, pixels)?;
    let n = v["subagents"].as_u64().unwrap() as usize;
    for j in jobs.iter_mut().take(n) {
        j.state["thread_cap"] = v["threads_per_process"].clone();
        j.persist()?;
    }
    v["dispatch"] = json!(&a[3..3 + n]);
    v["queue"] = json!(&a[3 + n..]);
    Ok(v)
}
#[test]
fn limits() {
    for (p, h, l, i, f, n) in [
        (20, 20, 64, 1., 20000, 8),
        (2, 5, 16, 1., 10000, 2),
        (10, 1, 16, 1., 10000, 1),
        (8, 8, 16, 1., 10000, 4),
        (8, 8, 16, 0.5, 10000, 2),
        (8, 0, 16, 1., 10000, 0),
        (8, 8, 16, 1., 2000, 0),
        (8, 8, 16, 0., 10000, 0),
        (0, 8, 16, 1., 10000, 0),
    ] {
        assert_eq!(plan(p, h, l, i, f, 1280)["subagents"], n);
    }
}
