/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Opt-in, bounded compatibility tracing. No guest state changes or extra GL/AL
//! queries. Host scopes are elapsed wall time and may overlap (or yield).
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fmt::{Arguments, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static ENABLED: AtomicBool = AtomicBool::new(false);
static DETAILED: AtomicBool = AtomicBool::new(false);
const HISTORY: usize = 160;
const WINDOW: Duration = Duration::from_secs(3);
const MAX_FRAME_SAMPLES: usize = 4096;

#[derive(Default)]
struct Ring(VecDeque<String>);
impl Ring {
    fn push(&mut self, args: Arguments<'_>) {
        let mut line = if self.0.len() == HISTORY {
            self.0.pop_front().unwrap_or_default()
        } else {
            String::with_capacity(128)
        };
        line.clear();
        let _ = line.write_fmt(args);
        if line.len() > 512 {
            let mut end = 512;
            while !line.is_char_boundary(end) { end -= 1; }
            line.truncate(end);
        }
        self.0.push_back(line);
    }
}

// Only the opt-in detailed trace has a watchdog. Copy diagnostic values,
// never expose Environment, guest memory, or native GL/AL state to its thread.
#[derive(Default)]
struct HangState {
    phase: &'static str,
    tid: usize,
    pc: u32,
    lr: u32,
    cpsr: u32,
    cpu_entries: u64,
    scheduler_ticks: u64,
    last_tick: Option<Instant>,
    last_frame: Option<Instant>,
    last_host: Option<(&'static str, u32, u32)>,
    recent: Ring,
}

fn start_watchdog(state: &Arc<Mutex<HangState>>) {
    let weak = Arc::downgrade(state);
    let result = std::thread::Builder::new()
        .name("compat-watchdog".into())
        .spawn(move || {
            const STALL: Duration = Duration::from_secs(4);
            let mut observed_frame = None;
            let mut reports = 0u32;
            let mut last_report: Option<Instant> = None;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let Some(shared) = weak.upgrade() else { break };
                let now = Instant::now();
                let Ok(state) = shared.try_lock() else { continue };
                // Do not mistake initial app startup or headless execution
                // for a stalled frame loop.
                let Some(frame) = state.last_frame else { continue };
                if observed_frame != Some(frame) {
                    observed_frame = Some(frame);
                    reports = 0;
                    last_report = None;
                }
                let age = now.saturating_duration_since(frame);
                if age < STALL || reports >= 3
                    || last_report.is_some_and(|last| now.saturating_duration_since(last) < STALL)
                {
                    continue;
                }
                let tick_age = state.last_tick.map(|t| now.saturating_duration_since(t));
                let last_host = state.last_host.map(|(symbol, pc, lr)|
                    format!("{symbol} pc={pc:#010x} lr={lr:#010x}")
                );
                let mut out = format!(
                    "COMPAT WATCHDOG no_host_swap_ms={} phase={} tid={} pc={:#010x} lr={:#010x} cpsr={:#010x} cpu_entries={} scheduler_ticks={} last_tick_age={tick_age:?} last_host={:?}\n",
                    age.as_millis(), state.phase, state.tid, state.pc, state.lr, state.cpsr,
                    state.cpu_entries, state.scheduler_ticks, last_host,
                );
                for line in state.recent.0.iter().skip(state.recent.0.len().saturating_sub(40)) {
                    let _ = writeln!(out, "COMPAT WATCHDOG recent {line}");
                }
                // No diagnostic mutex is held during I/O. Write straight to
                // the existing log file: stderr or SDL may itself be wedged.
                drop(state);
                drop(shared);
                use std::io::Write as _;
                let mut file = crate::log::get_log_file();
                let _ = file.write_all(out.as_bytes());
                reports += 1;
                last_report = Some(now);
            }
        });
    match result {
        Ok(_) => {
            log!("COMPAT WATCHDOG enabled (4s without a host swap; max 3 reports per stall)");
        }
        Err(error) => {
            log!("COMPAT WATCHDOG unavailable: {error}");
        }
    }
}

#[derive(Default)]
struct Cadence {
    last: Option<Instant>,
    frames: u64,
    samples: Vec<f64>,
    over33: u64,
    over50: u64,
}
impl Cadence {
    fn frame(&mut self, now: Instant) {
        self.frames += 1;
        if let Some(last) = self.last.replace(now) {
            let ms = now.saturating_duration_since(last).as_secs_f64() * 1000.0;
            if ms > 33.333 { self.over33 += 1; }
            if ms > 50.0 { self.over50 += 1; }
            if self.samples.len() < MAX_FRAME_SAMPLES {
                self.samples.push(ms);
            }
        }
    }
    fn report(&mut self, name: &str, seconds: f64) {
        self.samples.sort_unstable_by(f64::total_cmp);
        let percentile = |p: f64| {
            let idx = (self.samples.len() as f64 * p).ceil() as usize;
            self.samples.get(idx.saturating_sub(1)).copied().unwrap_or(0.0)
        };
        log!("COMPAT cadence={name} frames={} fps={:.2} samples={} p50_ms={:.3} p95_ms={:.3} p99_ms={:.3} over_33ms={} over_50ms={}", self.frames, self.frames as f64 / seconds.max(0.001), self.samples.len(), percentile(0.50), percentile(0.95), percentile(0.99), self.over33, self.over50);
        self.frames = 0;
        self.samples.clear();
        self.over33 = 0;
        self.over50 = 0;
    }
}

struct Trace {
    interval: Instant,
    reports: usize,
    previous_process_cpu: Option<f64>,
    calls: HashMap<&'static str, u64>,
    // SVC slot indices are dense and stable for the lifetime of a Dyld.
    indexed_calls: Vec<Option<(&'static str, u64)>>,
    counts: HashMap<&'static str, u64>,
    times: HashMap<&'static str, (u64, Duration)>,
    notes: HashMap<&'static str, usize>,
    cf_requested_ms: f64,
    watchdog: Option<Arc<Mutex<HangState>>>,
    lifetime: Ring,
    guest: Cadence,
    swap: Cadence,
}
impl Trace {
    fn new(detailed: bool) -> Self {
        let watchdog = detailed.then(|| Arc::new(Mutex::new(HangState::default())));
        if let Some(state) = &watchdog { start_watchdog(state); }
        Self {
            interval: Instant::now(), reports: 0, previous_process_cpu: process_cpu(),
            calls: HashMap::new(), indexed_calls: Vec::new(), counts: HashMap::new(), times: HashMap::new(),
            notes: HashMap::new(), cf_requested_ms: 0.0, watchdog, lifetime: Ring::default(),
            guest: Cadence::default(), swap: Cadence::default(),
        }
    }

    fn watch(&self, f: impl FnOnce(&mut HangState)) {
        if let Some(state) = &self.watchdog {
            if let Ok(mut state) = state.lock() { f(&mut state); }
        }
    }

    fn recent(&self, args: Arguments<'_>) {
        self.watch(|state| state.recent.push(args));
    }
}
thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
    // These are updated for virtually every guest/host dispatch. Don't borrow
    // Trace or hash a string just to increment a hot counter.
    static OBJC_MESSAGES: Cell<u64> = const { Cell::new(0) };
    static OBJC_CACHE_HITS: Cell<u64> = const { Cell::new(0) };
    static OBJC_CACHE_MISSES: Cell<u64> = const { Cell::new(0) };
    static CPU_RUNS: Cell<u64> = const { Cell::new(0) };
}

#[inline]
pub fn enabled() -> bool { ENABLED.load(Ordering::Relaxed) }

#[inline]
pub fn detailed() -> bool { enabled() && DETAILED.load(Ordering::Relaxed) }

fn with_trace(f: impl FnOnce(&mut Trace)) {
    if enabled() {
        // Never fail a guest operation because tracing was re-entered.
        let _ = TRACE.try_with(|cell| {
            if let Ok(mut state) = cell.try_borrow_mut() {
                if let Some(trace) = state.as_mut() { f(trace); }
            }
        });
    }
}

pub fn start(active: bool, detailed: bool, config: Arguments<'_>) {
    DETAILED.store(detailed, Ordering::Relaxed);
    ENABLED.store(active, Ordering::Relaxed);
    TRACE.with(|state| *state.borrow_mut() = active.then(|| Trace::new(detailed)));
    OBJC_MESSAGES.set(0);
    OBJC_CACHE_HITS.set(0);
    OBJC_CACHE_MISSES.set(0);
    CPU_RUNS.set(0);
    if active { log!("COMPAT start {config}"); }
}

pub fn event(args: Arguments<'_>) { if detailed() { with_trace(|t| t.recent(args)); } }
pub fn object(args: Arguments<'_>) { if detailed() { with_trace(|t| t.lifetime.push(args)); } }

/// First occurrences are also printed, so the log remains useful on hangs.
pub fn note(key: &'static str, args: Arguments<'_>) {
    with_trace(|t| {
        if detailed() { t.recent(args); }
        let count = t.notes.entry(key).or_default();
        if *count < 24 {
            log!("COMPAT {key}: {args}");
            *count += 1;
        }
    });
}

/// Count a call by its linked SVC index, deferring string hashing and the
/// aggregation of duplicate symbols until reporting. Fetch the guest LR only
/// when recording detailed history, not on every normal HLE call.
pub fn host_call(index: usize, symbol: &'static str, pc: u32, lr: impl FnOnce() -> u32) {
    with_trace(|t| {
        if t.indexed_calls.len() <= index {
            t.indexed_calls.resize(index + 1, None);
        }
        let entry = t.indexed_calls[index].get_or_insert((symbol, 0));
        if std::ptr::eq(entry.0, symbol) {
            entry.1 += 1;
        } else {
            // Defensive path if a different Dyld reuses the same index.
            *t.calls.entry(symbol).or_default() += 1;
        }
        if detailed() {
            let lr = lr();
            t.watch(|state| {
                state.phase = "host-call";
                state.last_host = Some((symbol, pc, lr));
                state.recent.push(format_args!("HLE {symbol} pc={pc:#010x} lr={lr:#010x}"));
            });
        }
    });
}

/// Mark a scheduler phase without dereferencing any guest state.
pub fn watch_stage(phase: &'static str) {
    if detailed() { with_trace(|t| t.watch(|state| state.phase = phase)); }
}

/// Copy the guest registers on the emulation thread. The observer never reads
/// the live CPU, and these are boundary snapshots rather than an interrupt PC.
pub fn watch_guest(phase: &'static str, tid: usize, pc: u32, lr: u32, cpsr: u32) {
    if detailed() {
        with_trace(|t| t.watch(|state| {
            state.phase = phase;
            state.tid = tid;
            state.pc = pc;
            state.lr = lr;
            state.cpsr = cpsr;
            if phase == "guest-run" { state.cpu_entries += 1; }
        }));
    }
}

#[inline]
pub fn objc_message() {
    if enabled() {
        OBJC_MESSAGES.set(OBJC_MESSAGES.get() + 1);
    }
}

#[inline]
pub fn objc_cache_result(hit: bool) {
    if enabled() {
        if hit {
            OBJC_CACHE_HITS.set(OBJC_CACHE_HITS.get() + 1);
        } else {
            OBJC_CACHE_MISSES.set(OBJC_CACHE_MISSES.get() + 1);
        }
    }
}

/// Keep exact Dynarmic entry counts. In summary mode only measure one in
/// every 32 entries, rotating the sample position to reduce periodic bias.
/// Full history mode still times every entry, as before.
#[inline]
pub fn cpu_run_start() -> Option<Instant> {
    if !enabled() {
        return None;
    }
    let seq = CPU_RUNS.get();
    CPU_RUNS.set(seq + 1);
    if DETAILED.load(Ordering::Relaxed) || (seq & 31) == ((seq >> 5) & 31) {
        Some(Instant::now())
    } else {
        None
    }
}

#[inline]
pub fn cpu_run_end(start: Option<Instant>) {
    if start.is_some() {
        let key = if detailed() { "dynarmic" } else { "dynarmic_sampled" };
        time_end(key, start);
    }
}

pub fn count(key: &'static str) { with_trace(|t| *t.counts.entry(key).or_default() += 1); }
pub fn cf_request(seconds: f64) {
    if seconds.is_finite() && seconds >= 0.0 {
        with_trace(|t| t.cf_requested_ms += seconds * 1000.0);
    }
}

#[inline]
pub fn time_start() -> Option<Instant> { enabled().then(Instant::now) }
pub fn time_end(key: &'static str, start: Option<Instant>) {
    if let Some(start) = start {
        let duration = start.elapsed();
        with_trace(|t| {
            let value = t.times.entry(key).or_default();
            value.0 += 1;
            value.1 += duration;
        });
    }
}

pub fn frame(guest: bool) {
    with_trace(|t| {
        let now = Instant::now();
        if guest { t.guest.frame(now); } else {
            t.swap.frame(now);
            t.watch(|state| state.last_frame = Some(now));
        }
    });
}

#[cfg(any(target_os = "android", target_os = "linux"))]
fn process_cpu() -> Option<f64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } != 0 { return None; }
    let usage = unsafe { usage.assume_init() };
    let seconds = |value: libc::timeval| value.tv_sec as f64 + value.tv_usec as f64 / 1e6;
    Some(seconds(usage.ru_utime) + seconds(usage.ru_stime))
}
#[cfg(not(any(target_os = "android", target_os = "linux")))]
fn process_cpu() -> Option<f64> { None }

fn report(t: &mut Trace, force: bool) {
    let now = Instant::now();
    let duration = now.saturating_duration_since(t.interval);
    if !force && duration < WINDOW { return; }
    let seconds = duration.as_secs_f64();
    let cpu_now = process_cpu();
    let cpu = match (cpu_now, t.previous_process_cpu) {
        (Some(now), Some(previous)) if seconds > 0.0 => format!("{:.1}", (now - previous).max(0.0) / seconds * 100.0),
        _ => "N/A".to_owned(),
    };
    log!("COMPAT interval_ms={:.3} cpu_one_core_percent={cpu}", seconds * 1000.0);
    t.guest.report("guest_submit", seconds);
    t.swap.report("host_swap", seconds);
    let mut counters: Vec<_> = t.counts.drain().collect();
    for (name, value) in [
        ("objc_messages", OBJC_MESSAGES.replace(0)),
        ("objc_cache_hit", OBJC_CACHE_HITS.replace(0)),
        ("objc_cache_miss", OBJC_CACHE_MISSES.replace(0)),
        ("dynarmic_runs", CPU_RUNS.replace(0)),
    ] {
        if value != 0 {
            counters.push((name, value));
        }
    }
    counters.sort_unstable_by_key(|(name, _)| *name);
    log!("COMPAT counts {counters:?} cf_requested_ms={:.3}", t.cf_requested_ms);
    t.cf_requested_ms = 0.0;
    let mut times: Vec<_> = t.times.drain().collect();
    times.sort_unstable_by_key(|(name, _)| *name);
    let mut time_line = String::new();
    for (name, (n, duration)) in times {
        let _ = write!(time_line, " {name}={:.3}ms/{n}", duration.as_secs_f64() * 1000.0);
    }
    log!("COMPAT elapsed_scopes (not exclusive):{time_line}");
    for (symbol, count) in t.indexed_calls.iter_mut().flatten() {
        if *count != 0 {
            *t.calls.entry(*symbol).or_default() += std::mem::take(count);
        }
    }
    let mut calls: Vec<_> = t.calls.drain().collect();
    calls.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    // Keep the less frequent initialization calls, which do not appear in
    // the normal top-20 profile. Bound the extra output to two reports.
    if t.reports < 2 {
        log!("COMPAT startup_host_inventory report={} distinct={}", t.reports, calls.len());
        for chunk in calls.iter().take(256).collect::<Vec<_>>().chunks(24) {
            log!("COMPAT startup_host_calls {chunk:?}");
        }
    }

    // Distinguish submitting a cleared frame from actually drawing geometry.
    // These are guest API counts; the host compositor does not contribute.
    let gl_calls: Vec<_> = calls.iter().filter(|(name, _)| name.starts_with("_gl")).collect();
    if !gl_calls.is_empty() {
        log!("COMPAT guest_gl_calls {gl_calls:?}");
    }
    t.reports = t.reports.saturating_add(1);

    calls.truncate(20);
    log!("COMPAT top_host_calls {calls:?}");
    t.interval = now;
    t.previous_process_cpu = cpu_now;
}

pub fn tick() {
    with_trace(|t| {
        t.watch(|state| {
            state.scheduler_ticks += 1;
            state.last_tick = Some(Instant::now());
        });
        report(t, false);
    });
}
pub fn finish(reason: &str) {
    with_trace(|t| {
        report(t, true);
        let mut recent = VecDeque::new();
        t.watch(|state| recent = state.recent.0.clone());
        log!("COMPAT history reason={reason} entries={}", recent.len());
        for entry in &recent { log!("COMPAT recent {entry}"); }
        log!("COMPAT object history entries={}", t.lifetime.0.len());
        for entry in &t.lifetime.0 { log!("COMPAT object {entry}"); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_keeps_latest_entries() {
        let mut ring = Ring::default();
        for i in 0..HISTORY + 6 { ring.push(format_args!("{i}")); }
        assert_eq!(ring.0.len(), HISTORY);
        assert_eq!(ring.0.front().unwrap(), "6");
        assert_eq!(ring.0.back().unwrap(), &(HISTORY + 5).to_string());
    }
    #[test]
    fn frame_thresholds() {
        let mut cadence = Cadence::default();
        let now = Instant::now();
        cadence.frame(now);
        cadence.frame(now + Duration::from_millis(16));
        cadence.frame(now + Duration::from_millis(60));
        cadence.frame(now + Duration::from_millis(120));
        assert_eq!((cadence.frames, cadence.over33, cadence.over50), (4, 2, 1));
    }
}
