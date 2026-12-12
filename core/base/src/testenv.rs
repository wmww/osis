//! Test support (doc-hidden): the `OSIS_*` environment variables tests and harnesses read, and
//! seed ranges from them. Reading the environment is this crate's one exception to "no I/O"; only
//! tests call it.

use std::ops::Range;

/// The file listing every `OSIS_*` variable anything in the repo reads (tests, harnesses,
/// tools, binaries), one per line; tools/policy.py checks it against the sources. Read at run
/// time so adding a name rebuilds nothing.
pub const KNOWN_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testenv-known.txt");

/// The names in `KNOWN_FILE`, read once per process. A set variable not listed is a typo.
pub fn known() -> &'static [String] {
    static KNOWN: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    KNOWN.get_or_init(|| {
        let text = std::fs::read_to_string(KNOWN_FILE).unwrap_or_else(|e| panic!("reading {KNOWN_FILE}: {e}"));
        text.split_whitespace().map(String::from).collect()
    })
}

fn is_known(var: &str) -> bool {
    known().iter().any(|k| k == var)
}

/// Names starting with this are throwaway probes (notes/build.md): never checked, never committed.
pub const PROBE_PREFIX: &str = "OSIS_PROBE_";

/// Panics, naming them, if set `OSIS_*` variables are not in `known()` (a typo would silently run
/// defaults); `PROBE_PREFIX` names are exempt. The environment is scanned once per process.
pub fn check_known() {
    static UNKNOWN: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let unknown = UNKNOWN.get_or_init(|| {
        std::env::vars_os()
            .filter_map(|(k, _)| k.into_string().ok())
            .filter(|k| k.starts_with("OSIS_") && !k.starts_with(PROBE_PREFIX) && !is_known(k))
            .collect()
    });
    assert!(unknown.is_empty(), "unknown environment variables {unknown:?}: use a file, or add it to core/base/testenv-known.txt (a throwaway probe: name it {PROBE_PREFIX}*)");
}

/// `var` as a decimal u64, `None` when unset or empty; panics when unparsable or not in `known()`,
/// and on any unknown `OSIS_*` variable. A set value is printed once per process, past libtest's
/// capture.
pub fn u64_var(var: &str) -> Option<u64> {
    assert!(is_known(var), "{var} is not in core/base/testenv-known.txt");
    check_known();
    let v = std::env::var(var).ok().filter(|v| !v.is_empty())?;
    let n = v.parse().unwrap_or_else(|_| panic!("{var}={v:?} is not a decimal u64"));
    static SEEN: std::sync::Mutex<std::collections::BTreeSet<String>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
    if SEEN.lock().unwrap_or_else(|e| e.into_inner()).insert(var.to_string()) {
        visible(true, &format!("testenv: {var}={n}"));
    }
    Some(n)
}

/// Whether end-of-run checks run (they do unless `OSIS_NO_END_CHECKS=1`, a by-hand replay
/// switch): the sync differential's checks at quiet (`history::check`) and each engine's
/// end-of-history check at its drop. Skipped, a failing world can be inspected after its run
/// instead of panicking first. Read once per process.
pub fn end_checks() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| u64_var("OSIS_NO_END_CHECKS") != Some(1))
}

/// `var` as a string, `None` when unset or empty; panics when not in `known()`, and on any
/// unknown `OSIS_*` variable.
pub fn str_var(var: &str) -> Option<String> {
    assert!(is_known(var), "{var} is not in core/base/testenv-known.txt");
    check_known();
    std::env::var(var).ok().filter(|v| !v.is_empty())
}

/// A panic payload's message (`panic!` gives a `&str` or a `String`), else empty.
pub fn panic_message(p: &(dyn std::any::Any + Send)) -> &str {
    p.downcast_ref::<&str>().copied().or_else(|| p.downcast_ref::<String>().map(String::as_str)).unwrap_or("")
}

/// A harness's seed range: `default`, or from `start_var` (first seed) and `seeds_var` (how
/// many). Panics on an unparsable value or zero seeds. `Display` says the range and which
/// variables set it; `announce` prints that.
#[derive(Clone, Debug)]
pub struct Seeds {
    pub range: Range<u64>,
    /// Either variable was set.
    pub overridden: bool,
    vars: String,
}

/// Fixed pseudo-random picks for a test's edits (xorshift64 from `seed`, never a zero state):
/// each call gives a value below its bound (0 for a bound of 0).
pub fn picker(seed: u64) -> impl FnMut(usize) -> usize {
    let mut x = 0x9e37_79b9_7f4a_7c15 ^ seed;
    move |n| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n.max(1) as u64) as usize
    }
}

/// A property's small size, the gate's (notes/testing.md, Sizes): a tenth of its large size, at
/// least 1; the large size under `OSIS_FULL=1` (release checks). Breadth belongs to release checks:
/// per-branch runs at large size found few bugs for their cost (notes/testing.md, What finds bugs).
pub fn large_n(full: u64) -> u64 {
    if u64_var("OSIS_FULL") == Some(1) { full } else { (full / 10).max(1) }
}

/// [`large_n`] for a default seed range: the same start, a tenth of the seeds unless `OSIS_FULL=1`.
pub fn large(full: Range<u64>) -> Range<u64> {
    full.start..full.start + large_n(full.end.saturating_sub(full.start))
}

impl Seeds {
    pub fn from_env(start_var: &str, seeds_var: &str, default: Range<u64>) -> Seeds {
        let (start, n) = (u64_var(start_var), u64_var(seeds_var));
        let first = start.unwrap_or(default.start);
        let count = n.unwrap_or(default.end.saturating_sub(default.start));
        assert!(count > 0, "zero seeds ({seeds_var}={n:?}, default {default:?})");
        let set: Vec<String> = [(start_var, start), (seeds_var, n)].iter().filter_map(|(k, v)| v.map(|v| format!("{k}={v}"))).collect();
        let vars = if set.is_empty() { "defaults".to_string() } else { set.join(" ") };
        Seeds { range: first..first.checked_add(count).expect("seed range overflows u64"), overridden: start.is_some() || n.is_some(), vars }
    }

    /// Prints `name: <self>` on stderr; when overridden, past libtest's capture, so a passing run
    /// shows the range without `--nocapture`.
    pub fn announce(&self, name: &str) {
        visible(self.overridden, &format!("{name}: {self}"));
    }

    /// `run_seeds` over this range, announced (`announce`), its summary past libtest's capture
    /// when overridden.
    pub fn run<T: Send>(&self, name: &str, replay: impl Fn(u64) -> String + Sync, f: impl Fn(u64) -> T + Sync) -> Vec<T> {
        self.announce(name);
        let seeds: Vec<u64> = self.range.clone().collect();
        run_seeds(name, &seeds, self.overridden, replay, f)
    }
}

impl std::fmt::Display for Seeds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} seeds from {} ({})", self.range.end - self.range.start, self.range.start, self.vars)
    }
}

/// A coverage floor over a seed range (notes/test-harnesses.md, Coverage floors): the seeds'
/// tallies (one per seed) sum to at least `per` per `over` seeds, rounded down. A rate checked at
/// every size: set at most what any one seed reaches (under 1 where a seed may reach none) and well
/// under the mean, a replay of one seed asks what that seed gives and a larger range
/// proportionally more. Prints the tally (and the least a seed gave) either way.
pub fn reach_floor(what: &str, per_seed: impl IntoIterator<Item = usize>, per: usize, over: usize) {
    let (mut n, mut k, mut least) = (0, 0, usize::MAX);
    for x in per_seed {
        (n, k, least) = (n + x, k + 1, least.min(x));
    }
    let floor = k * per / over;
    eprintln!("{what}: {n} over {k} seeds (least {least} in a seed; floor {floor}, {per} per {over} seeds)");
    assert!(n >= floor, "{what}: {n} over {k} seeds, under the floor {floor} ({per} per {over} seeds)");
}

/// `line` on stderr: written straight to the stream when `uncaptured` (libtest captures only
/// `eprintln!`), else through `eprintln!`.
pub fn visible(uncaptured: bool, line: &str) {
    if uncaptured {
        use std::io::Write;
        let _ = writeln!(std::io::stderr().lock(), "{line}");
    } else {
        eprintln!("{line}");
    }
}

/// The seed of one iteration of a loop of random runs, from its coordinates (the run's seed, the
/// round, the index, ...): a hash, so no two iterations share a seed, as `round * k + i` does
/// once `i` reaches `k`, and no iteration's seed is another run's. crdt-model's `gen::seed_at` is
/// the same function (the models depend on no osis crate).
pub fn seed_at(coords: &[u64]) -> u64 {
    coords.iter().fold(0x5eed, |h, c| splitmix(splitmix(h) ^ c))
}

/// splitmix64's output step: a bijection on `u64` scattering nearby inputs.
fn splitmix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

// The seed runner (notes/test-harnesses.md, Seed runners).

/// A thread per core, or the number in env `var`.
pub fn threads(var: &str) -> usize {
    u64_var(var).map_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()), |n| n as usize).max(1)
}

thread_local! {
    /// CPU nanoseconds of the ended threads `par_map` and `run_jobs` ran for this one (`Cpu`).
    static CHILD_NS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A reading of the CPU time spent on the calling thread's work: its own, plus that of every
/// thread `par_map` or `run_jobs` ran for it (nested) once that thread's share ended. A test's or
/// job's cost while others run in the same process. Zero where a thread's CPU clock cannot be read
/// (not Linux).
#[derive(Clone, Copy)]
pub struct Cpu(u64);

impl Cpu {
    pub fn now() -> Cpu {
        Cpu(thread_clock().and_then(|c| cpu_ns(&c)).unwrap_or(0) + CHILD_NS.get())
    }

    /// Nanoseconds spent since `self`.
    pub fn ns_since(self) -> u64 {
        Cpu::now().0.saturating_sub(self.0)
    }
}

/// Adds `ns` of an ended helper thread to the calling thread's `Cpu`.
fn add_child_cpu(ns: u64) {
    CHILD_NS.set(CHILD_NS.get() + ns);
}

/// `f` over `items` on up to `threads` threads, results in order; the threads' CPU counts in the
/// caller's `Cpu`.
pub fn par_map<T: Send>(items: &[u64], threads: usize, f: impl Fn(u64) -> T + Sync) -> Vec<T> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let threads = threads.clamp(1, items.len().max(1));
    let next = AtomicUsize::new(0);
    let (f, next) = (&f, &next);
    let mut out: Vec<(usize, T)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(move || {
                    let cpu = Cpu::now();
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&x) = items.get(i) else { break };
                        mine.push((i, f(x)));
                    }
                    (mine, cpu.ns_since())
                })
            })
            .collect();
        let mut out = Vec::new();
        for h in hs {
            let (mine, ns) = h.join().expect("par_map thread");
            add_child_cpu(ns);
            out.extend(mine);
        }
        out
    });
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}

/// Work running at once across every pooled run in the process (`Permit`): a thread per core
/// (`OSIS_SEED_THREADS` overrides), so concurrent tests, and a run's seeds and their parts, share
/// the cores instead of each starting a busy thread per core.
fn permits() -> &'static (std::sync::Mutex<usize>, std::sync::Condvar) {
    static P: std::sync::OnceLock<(std::sync::Mutex<usize>, std::sync::Condvar)> = std::sync::OnceLock::new();
    P.get_or_init(|| (std::sync::Mutex::new(threads("OSIS_SEED_THREADS")), std::sync::Condvar::new()))
}

thread_local! {
    /// This thread holds a permit.
    static HOLDS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn take_permit() {
    assert!(!HOLDS.get(), "a thread holds one permit at most");
    let (m, cv) = permits();
    let mut free = cv.wait_while(m.lock().unwrap_or_else(|e| e.into_inner()), |n| *n == 0).unwrap_or_else(|e| e.into_inner());
    *free -= 1;
    HOLDS.set(true);
}

fn give_permit() {
    let (m, cv) = permits();
    *m.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    HOLDS.set(false);
    cv.notify_one();
}

/// One of the process's permits (`permits`), held until dropped (a panic included).
pub struct Permit(());

impl Permit {
    pub fn take() -> Permit {
        take_permit();
        Permit(())
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        give_permit();
    }
}

/// `f` over `items` on up to `threads` threads, each call holding a permit (`Permit`), results in
/// order. A caller holding a permit gives it up until every call is done, so a pooled run's seeds
/// can spread their parts over the pool's threads without holding more than their share.
pub fn pooled_map<T: Send>(items: &[u64], threads: usize, f: impl Fn(u64) -> T + Sync) -> Vec<T> {
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            take_permit();
        }
    }
    let _back = HOLDS.get().then(|| {
        give_permit();
        Back
    });
    par_map(items, threads, |x| {
        let _p = Permit::take();
        f(x)
    })
}

/// `f`, a panic as an error.
pub fn caught<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|e| {
        Err(format!("panicked: {}", panic_message(&*e)))
    })
}

/// A job of `run_jobs` (a seed of `run_seeds`) is marked hung once its thread has used this many CPU-seconds on it
/// (a livelock), or has used no CPU at all for this many seconds (a deadlock); where a thread's
/// CPU time cannot be read (not Linux), once it has run this many seconds of wall time.
/// `OSIS_SEED_TIMEOUT_SECS` overrides; 0 is refused. Per run of the seed: each candidate of a
/// shrink and each replay after it counts afresh (`new_run`), so a full-size shrink, many runs
/// long, is not hung (`SHRINK_CANDIDATES` bounds it). CPU time, not wall time: a seed starved by
/// load (a `nice 19` run beside others at load 30-50 took 701 s for a 5 CPU-s seed) is not
/// hung. Only the seed's thread counts: a seed waiting on threads it spawned reads as blocked
/// (seeds are single-threaded). Minor consequence, test-only: near 0 every seed is hung; at
/// infinity a hung seed hangs the run silently. 600 is far past any seed's cost (the slowest
/// take seconds).
pub const SEED_TIMEOUT_SECS: u64 = 600;

/// The calling thread's CPU clock: its `/proc` schedstat file, `None` where there is none.
fn thread_clock() -> Option<std::path::PathBuf> {
    let task = std::fs::read_link("/proc/thread-self").ok()?;
    let clock = std::path::Path::new("/proc").join(task).join("schedstat");
    cpu_ns(&clock).map(|_| clock)
}

/// Nanoseconds the thread of `clock` (from `thread_clock`) has run on a CPU; `None` once the
/// thread is gone.
fn cpu_ns(clock: &std::path::Path) -> Option<u64> {
    std::fs::read_to_string(clock).ok()?.split_whitespace().next()?.parse().ok()
}

/// Seconds between `run_jobs` progress lines. At 0 a line per wake; at infinity a long run is
/// silent until its summary.
const PROGRESS_SECS: u64 = 60;

/// Seconds `run_jobs` waits, before exiting on hung jobs, for each to print its backtrace at a
/// checkpoint. At 0 a job marked hung just before the end never prints one; at infinity a job
/// stuck below every checkpoint holds the exit. Checkpoints come per sync round (milliseconds).
const TRACE_GRACE_SECS: u64 = 10;

/// The job a runner thread is on, for `checkpoint`.
struct JobCtx {
    label: String,
    hung: std::sync::atomic::AtomicBool,
    traced: std::sync::atomic::AtomicBool,
    /// `hung` answered true once
    ended: std::sync::atomic::AtomicBool,
    last: std::sync::Mutex<Option<(&'static std::panic::Location<'static>, std::time::Instant)>>,
    /// where the job's latest run began (`new_run`), for `Run::judge` to count from: its thread's
    /// CPU clock (`None` without one) and the instant
    began: std::sync::Mutex<Option<(Option<u64>, std::time::Instant)>>,
}

impl JobCtx {
    fn last(&self) -> String {
        match *self.last.lock().unwrap_or_else(|e| e.into_inner()) {
            Some((at, t)) => format!("last checkpoint {at}, {} s ago", t.elapsed().as_secs()),
            None => "no checkpoint reached".to_string(),
        }
    }
}

thread_local! {
    static CURRENT: std::cell::RefCell<Option<std::sync::Arc<JobCtx>>> = const { std::cell::RefCell::new(None) };
}

/// A point a harness passes often (a sync round, a settle loop). Inside a `run_jobs` job it
/// records where the job is; once the job is marked hung, the first checkpoint it passes prints
/// its thread's backtrace past libtest's capture (another thread's stack cannot be read).
/// Outside a runner it does nothing.
#[track_caller]
pub fn checkpoint() {
    let at = std::panic::Location::caller();
    CURRENT.with(|c| {
        let Some(ctx) = c.borrow().clone() else { return };
        *ctx.last.lock().unwrap_or_else(|e| e.into_inner()) = Some((at, std::time::Instant::now()));
        if ctx.hung.load(std::sync::atomic::Ordering::Relaxed) && !ctx.traced.swap(true, std::sync::atomic::Ordering::Relaxed) {
            visible(true, &format!("{} (hung) at {at}:\n{}", ctx.label, std::backtrace::Backtrace::force_capture()));
        }
    });
}

/// Whether the calling `run_jobs` job is marked hung, the first time it is asked after the mark
/// (later calls, a shrink's candidates among them, run on unbounded). A harness loop with no bound
/// of its own (a network delivering at one instant) ends there as a failure naming itself, so a
/// storm fails as a storm. Outside a job, false.
pub fn hung() -> bool {
    CURRENT.with(|c| c.borrow().as_ref().is_some_and(|ctx| ctx.hung.load(std::sync::atomic::Ordering::Relaxed) && !ctx.ended.swap(true, std::sync::atomic::Ordering::Relaxed)))
}

/// The calling `run_jobs` job begins another run of its seed (a shrink's candidate, a replay of
/// what the shrink found): `SEED_TIMEOUT_SECS` counts from here. Outside a job, nothing.
fn new_run() {
    CURRENT.with(|c| {
        let Some(ctx) = c.borrow().clone() else { return };
        let cpu = thread_clock().and_then(|c| cpu_ns(&c));
        *ctx.began.lock().unwrap_or_else(|e| e.into_inner()) = Some((cpu, std::time::Instant::now()));
    });
}

/// A job being run.
struct Run {
    start: std::time::Instant,
    ctx: std::sync::Arc<JobCtx>,
    /// when its latest run began (`new_run`), else `start`
    run_start: std::time::Instant,
    /// its thread's CPU clock (`thread_clock`), and that clock at its latest run's start
    clock: Option<(std::path::PathBuf, u64)>,
    /// the CPU clock last read, and when it was last seen to move
    cpu: u64,
    moved: std::time::Instant,
}

impl Run {
    /// Why the job is hung at `now`, or else the earliest instant it could be: CPU time
    /// grows no faster than wall time, and a clock unmoved since `moved` stays so at best.
    fn judge(&mut self, now: std::time::Instant, limit: std::time::Duration) -> Result<std::time::Instant, String> {
        let limit_secs = limit.as_secs();
        if let Some((cpu, at)) = self.ctx.began.lock().unwrap_or_else(|e| e.into_inner()).take() {
            self.run_start = at;
            if let (Some((_, from)), Some(cpu)) = (&mut self.clock, cpu) {
                *from = cpu;
            }
        }
        let Some(cpu) = self.clock.as_ref().and_then(|(c, _)| cpu_ns(c)) else {
            return if now >= self.run_start + limit { Err(format!("ran past {limit_secs} s")) } else { Ok(self.run_start + limit) };
        };
        if cpu != self.cpu {
            (self.cpu, self.moved) = (cpu, now);
        }
        let used = std::time::Duration::from_nanos(cpu.saturating_sub(self.clock.as_ref().map_or(0, |c| c.1)));
        if used >= limit {
            return Err(format!("used {limit_secs} CPU-s"));
        }
        if now >= self.moved + limit {
            return Err(format!("used no CPU for {limit_secs} s"));
        }
        Ok((now + (limit - used)).min(self.moved + limit))
    }
}

/// `f(seed)` for every seed on `threads("OSIS_SEED_THREADS")` threads, a panic as its seed's
/// failure; results in seed order (`run_jobs`, each seed named with `replay(seed)`). Panics on no
/// seeds, then, after the summary, with every failure and hung seed in seed order.
pub fn run_seeds<T: Send>(name: &str, seeds: &[u64], visible_summary: bool, replay: impl Fn(u64) -> String + Sync, f: impl Fn(u64) -> T + Sync) -> Vec<T> {
    let label = |seed: &u64| format!("seed {seed} (replay: {})", replay(*seed));
    let results = run_jobs(name, seeds, threads("OSIS_SEED_THREADS"), visible_summary, label, |seed| f(*seed));
    let fails: Vec<String> = results.iter().zip(seeds).filter_map(|(r, s)| r.as_ref().err().map(|e| format!("{}: {e}", label(s)))).collect();
    if !fails.is_empty() {
        panic!("{name}: {} of {} seeds failed or hung:\n{}", fails.len(), seeds.len(), fails.join("\n\n"));
    }
    results.into_iter().flatten().collect()
}

/// `f(job)` for every job on `threads` threads, a panic as its job's failure; results in job
/// order, `Err` for a failed or hung job. Panics on no jobs. A job past `SEED_TIMEOUT_SECS` (CPU
/// time, or no CPU at all; see there) is marked hung (named with `label(job)`; its backtrace at
/// its next `checkpoint`) and a new thread takes its place; a hung job that ends later is still a
/// failure. Each failing or hung job is printed with its label as it happens, a progress line
/// every `PROGRESS_SECS`, all past libtest's capture; then a summary line (past it when
/// `visible_summary`) ending with the ended jobs' CPU-seconds (`Cpu`; tools/gate_failures.py lists
/// a gate's properties by it), which also count in the caller's `Cpu`. A hung thread cannot be stopped or joined: if hung jobs are still running
/// when the rest is done, or as many jobs are hung as there are threads, the runner prints every
/// failure and hung job and exits the process (101).
pub fn run_jobs<J: Sync, T: Send>(name: &str, jobs: &[J], threads: usize, visible_summary: bool, label: impl Fn(&J) -> String + Sync, f: impl Fn(&J) -> T + Sync) -> Vec<Result<T, String>> {
    use std::collections::BTreeMap;
    use std::sync::atomic::Ordering::Relaxed;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};
    assert!(!jobs.is_empty(), "{name}: no jobs to run");
    let threads = threads.clamp(1, jobs.len());
    let limit_secs = u64_var("OSIS_SEED_TIMEOUT_SECS").unwrap_or(SEED_TIMEOUT_SECS);
    assert!(limit_secs > 0, "OSIS_SEED_TIMEOUT_SECS=0: every seed would be hung");
    let limit = Duration::from_secs(limit_secs);
    let t0 = Instant::now();
    struct State<T> {
        next: usize,
        /// by job index
        running: BTreeMap<usize, Run>,
        results: Vec<Option<Result<T, String>>>,
        /// marked hung (running or ended since), and why
        hung: BTreeMap<usize, String>,
        failed: usize,
        /// CPU nanoseconds of the ended jobs (`Cpu`)
        cpu_ns: u64,
        /// workers not on a hung job
        live: usize,
        stop: bool,
    }
    let state = Mutex::new(State { next: 0, running: BTreeMap::new(), results: (0..jobs.len()).map(|_| None).collect(), hung: BTreeMap::new(), failed: 0, cpu_ns: 0, live: threads, stop: false });
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let wake = Condvar::new();
    let (f, label, lock, wake) = (&f, &label, &lock, &wake);
    let worker = move || {
        let clock = thread_clock();
        loop {
            let (i, job, ctx) = {
                let mut g = lock();
                let i = g.next;
                let Some(job) = jobs.get(i).filter(|_| !g.stop) else {
                    g.live -= 1;
                    wake.notify_all();
                    return;
                };
                g.next += 1;
                let ctx = Arc::new(JobCtx { label: label(job), hung: false.into(), traced: false.into(), ended: false.into(), last: Mutex::new(None), began: Mutex::new(None) });
                let clock = clock.as_ref().and_then(|c| Some((c.clone(), cpu_ns(c)?)));
                let now = Instant::now();
                g.running.insert(i, Run { start: now, ctx: ctx.clone(), run_start: now, cpu: clock.as_ref().map_or(0, |c| c.1), clock, moved: now });
                (i, job, ctx)
            };
            CURRENT.with(|c| *c.borrow_mut() = Some(ctx.clone()));
            let cpu = Cpu::now();
            let r = caught(|| Ok(f(job)));
            let cpu = cpu.ns_since();
            CURRENT.with(|c| *c.borrow_mut() = None);
            let mut g = lock();
            g.cpu_ns += cpu;
            let run = g.running.remove(&i).expect("running");
            let why = g.hung.get(&i).cloned();
            let r = match &why {
                Some(why) => {
                    let end = match &r {
                        Ok(_) => "passed".to_string(),
                        Err(e) => format!("failed: {e}"),
                    };
                    Err(format!("hung: {why}; ended after {} s, {end}", run.start.elapsed().as_secs()))
                }
                None => r,
            };
            if let Err(e) = &r {
                g.failed += usize::from(why.is_none());
                visible(true, &format!("{name}: {}: {e}\n", ctx.label));
            }
            if let Some(slot) = g.results.get_mut(i) {
                *slot = Some(r);
            }
            wake.notify_all();
            if why.is_some() {
                // replaced when it was marked
                return;
            }
        }
    };
    let worker = &worker;
    let summary = |g: &State<T>| {
        let done = g.results.iter().filter(|r| r.is_some()).count();
        format!("{name}: {done} of {} run, {} failing, {} hung, {threads} threads, {:.1} s, {:.1} CPU-s", jobs.len(), g.failed, g.hung.len(), t0.elapsed().as_secs_f64(), g.cpu_ns as f64 / 1e9)
    };
    // every failure in job order, with its replay line
    let failures = |g: &State<T>| -> Vec<String> {
        let why = |i: usize, r: &Option<Result<T, String>>| match r {
            Some(Ok(_)) => None,
            Some(Err(e)) => Some(e.clone()),
            None => Some(match g.hung.get(&i) {
                Some(why) => format!("hung: {why}, still running"),
                None => "not run: the run stopped with every thread on a hung job".to_string(),
            }),
        };
        g.results.iter().zip(jobs).enumerate().filter_map(|(i, (r, s))| why(i, r).map(|e| format!("{}: {e}", label(s)))).collect()
    };
    let results = std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(worker);
        }
        let mut g = lock();
        let mut progress = t0 + Duration::from_secs(PROGRESS_SECS);
        while g.live > 0 {
            let now = Instant::now();
            let mut due = progress;
            let mut late = Vec::new();
            let st = &mut *g;
            for (i, run) in st.running.iter_mut().filter(|(i, _)| !st.hung.contains_key(i)) {
                match run.judge(now, limit) {
                    Ok(t) => due = due.min(t),
                    Err(why) => late.push((*i, run.ctx.clone(), why)),
                }
            }
            for (i, ctx, why) in late {
                ctx.hung.store(true, Relaxed);
                visible(true, &format!("{name}: {} {why} (OSIS_SEED_TIMEOUT_SECS): hung, moving on ({}; its backtrace prints at its next checkpoint; rerun it alone with --nocapture and its harness's trace, OSIS_NODE_TRACE or OSIS_SYNC_TRACE, to see what it does)\n", ctx.label, ctx.last()));
                g.hung.insert(i, why);
                g.live -= 1;
                let stuck = g.running.keys().filter(|i| g.hung.contains_key(i)).count();
                if stuck >= threads {
                    g.stop = true;
                } else {
                    g.live += 1;
                    s.spawn(worker);
                }
            }
            if now >= progress {
                visible(true, &format!("{} (running)", summary(&g)));
                progress += Duration::from_secs(PROGRESS_SECS);
            }
            g = wake.wait_timeout(g, due.saturating_duration_since(Instant::now())).unwrap_or_else(|e| e.into_inner()).0;
        }
        if g.running.values().any(|r| !r.ctx.traced.load(Relaxed)) {
            // let the hung jobs reach a checkpoint and print their backtraces
            drop(g);
            let until = Instant::now() + Duration::from_secs(TRACE_GRACE_SECS);
            while Instant::now() < until && lock().running.values().any(|r| !r.ctx.traced.load(Relaxed)) {
                std::thread::sleep(Duration::from_millis(100));
            }
            g = lock();
        }
        let summary = summary(&g);
        let fails = failures(&g);
        let stuck: Vec<String> = g.running.values().map(|r| format!("  {} running {} s, {}", r.ctx.label, r.start.elapsed().as_secs(), r.ctx.last())).collect();
        if !stuck.is_empty() {
            visible(true, &format!("{summary}\nfailures:\n{}\nstill running (hung; a thread cannot be stopped, so the process exits):\n{}", fails.join("\n\n"), stuck.join("\n")));
            std::process::exit(101);
        }
        visible(visible_summary, &summary);
        add_child_cpu(g.cpu_ns);
        std::mem::take(&mut g.results)
    });
    results.into_iter().map(|r| r.unwrap_or_else(|| Err("not run".to_string()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn run_on(clock: Option<std::path::PathBuf>, start: Instant) -> Run {
        let ctx = std::sync::Arc::new(JobCtx { label: String::new(), hung: false.into(), traced: false.into(), ended: false.into(), last: std::sync::Mutex::new(None), began: std::sync::Mutex::new(None) });
        let clock = clock.map(|c| {
            let n = cpu_ns(&c).unwrap();
            (c, n)
        });
        Run { start, ctx, run_start: start, cpu: clock.as_ref().map_or(0, |c| c.1), clock, moved: start }
    }

    // `hung` answers true once after the job's mark, so a shrink's later candidates are not all
    // ended at their first delivery
    #[test]
    fn hung_answers_once_after_the_mark() {
        let ctx = std::sync::Arc::new(JobCtx { label: String::new(), hung: false.into(), traced: false.into(), ended: false.into(), last: std::sync::Mutex::new(None), began: std::sync::Mutex::new(None) });
        assert!(!hung(), "outside a job");
        CURRENT.with(|c| *c.borrow_mut() = Some(ctx.clone()));
        let before = hung();
        ctx.hung.store(true, std::sync::atomic::Ordering::Relaxed);
        let (first, then) = (hung(), hung());
        CURRENT.with(|c| *c.borrow_mut() = None);
        assert_eq!((before, first, then), (false, true, false));
    }

    // a seed is hung by the CPU its thread used, not by the wall time it took (a starved seed
    // is not hung), or by using none at all (blocked); wall time only without a CPU clock
    //
    #[test]
    fn seed_hung_by_cpu_time() {
        let Some(clock) = thread_clock() else { return };
        let limit = Duration::from_millis(30);
        // busy: hung once its CPU time passes the limit
        let mut run = run_on(Some(clock.clone()), Instant::now());
        assert!(run.judge(Instant::now(), limit).is_ok());
        let mut x = 0u64;
        while cpu_ns(&clock).unwrap() < run.clock.as_ref().unwrap().1 + 40_000_000 {
            x = std::hint::black_box(x.wrapping_add(1));
        }
        assert_eq!(run.judge(Instant::now(), limit), Err("used 0 CPU-s".to_string()));
        // long past the limit in wall time but with little CPU used, moving since last read:
        // not hung
        let long_ago = Instant::now() - Duration::from_secs(5);
        let mut run = run_on(Some(clock.clone()), long_ago);
        run.cpu -= 1;
        let due = run.judge(Instant::now(), Duration::from_secs(1)).unwrap();
        assert!(due > Instant::now());
        // a thread that uses no CPU (blocked) for the limit: hung
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let (ctx, crx) = std::sync::mpsc::channel();
        let h = std::thread::spawn(move || {
            ctx.send(thread_clock().unwrap()).unwrap();
            rx.recv().unwrap();
        });
        let blocked = crx.recv().unwrap();
        let mut run = run_on(Some(blocked), long_ago);
        let mut judged = run.judge(Instant::now(), Duration::from_secs(1));
        if judged.is_ok() {
            // it was still on its way into recv: judged from now on, a moment later
            run.moved = long_ago;
            judged = run.judge(Instant::now(), Duration::from_secs(1));
        }
        assert_eq!(judged, Err("used no CPU for 1 s".to_string()));
        tx.send(()).unwrap();
        h.join().unwrap();
        // no CPU clock: wall time
        let mut run = run_on(None, long_ago);
        assert_eq!(run.judge(Instant::now(), Duration::from_secs(1)), Err("ran past 1 s".to_string()));
        assert!(run_on(None, Instant::now()).judge(Instant::now(), Duration::from_secs(1)).is_ok());
    }

    // a seed's timeout counts per run: a shrink's candidates together past the limit, each
    // under it, are not hung; one candidate past it is; without a CPU clock, wall time per run
    //
    #[test]
    fn seed_timeout_counts_each_run_of_a_shrink() {
        let Some(clock) = thread_clock() else { return };
        let limit = Duration::from_millis(30);
        let spin = |ns: u64| {
            let end = cpu_ns(&clock).unwrap() + ns;
            let mut x = 0u64;
            while cpu_ns(&clock).unwrap() < end {
                x = std::hint::black_box(x.wrapping_add(1));
            }
        };
        let mut run = run_on(Some(clock.clone()), Instant::now());
        CURRENT.with(|c| *c.borrow_mut() = Some(run.ctx.clone()));
        // five candidates of 20 ms each: 100 ms in all
        let mut tried = 0;
        let mut judged = Vec::new();
        let s = shrink(vec![1u32; 5], 5, |_| {
            tried += 1;
            spin(20_000_000);
            judged.push(run.judge(Instant::now(), limit).is_ok());
            false
        }, |_| Vec::new(), |_: &[u32], _| {});
        assert_eq!((s.candidates, tried), (5, 5));
        assert_eq!(judged, vec![true; 5], "each candidate under the limit");
        // the run after the shrink counts afresh too; one past the limit is hung
        assert!(run.judge(Instant::now(), limit).is_ok());
        spin(40_000_000);
        assert!(run.judge(Instant::now(), limit).is_err());
        // no CPU clock: a new run moves the wall start
        let mut run = run_on(None, Instant::now() - Duration::from_secs(5));
        CURRENT.with(|c| *c.borrow_mut() = Some(run.ctx.clone()));
        assert!(run.judge(Instant::now(), Duration::from_secs(1)).is_err());
        new_run();
        assert!(run.judge(Instant::now(), Duration::from_secs(1)).is_ok());
        CURRENT.with(|c| *c.borrow_mut() = None);
    }

    // a caller's `Cpu` counts the CPU of the threads par_map and run_jobs ran for it, nested,
    // and a run_jobs summary carries it
    #[test]
    fn cpu_counts_helper_threads() {
        if thread_clock().is_none() {
            return;
        }
        // each call spins 10 ms of its own thread's CPU
        let spin = |_| {
            let c = thread_clock().unwrap();
            let end = cpu_ns(&c).unwrap() + 10_000_000;
            while cpu_ns(&c).unwrap() < end {}
        };
        // the helpers' share alone: this thread's clock lags up to a tick (schedstat), so
        // subtracting its own time read apart from `Cpu` can come out short
        let child = CHILD_NS.get();
        par_map(&[0, 1, 2, 3], 2, spin);
        let helpers = CHILD_NS.get() - child;
        assert!(helpers >= 40_000_000, "{helpers} ns");
        let cpu = Cpu::now();
        run_jobs("cpu", &[0u64, 1], 2, false, |j| j.to_string(), |_| par_map(&[0, 1], 2, spin));
        assert!(cpu.ns_since() >= 40_000_000, "{} ns", cpu.ns_since());
    }

    // a shrink counts its candidates and finds a planted failure's two steps among 40 in under
    // a hundred, simpler forms included; a budget stops it with its progress
    #[test]
    fn shrink_finds_a_planted_failure_in_few_candidates() {
        let steps: Vec<u32> = (0..40).collect();
        let fails = |h: &[u32]| h.contains(&7) && h.iter().any(|x| (30..=31).contains(x));
        // 31 simplifies to 30 (still failing), 30 to nothing simpler
        let simpler = |x: &u32| if *x == 31 { vec![30] } else { Vec::new() };
        let mut seen = Vec::new();
        let s = shrink(steps.clone(), SHRINK_CANDIDATES, fails, simpler, |h: &[u32], n| seen.push((h.len(), n)));
        assert_eq!(s.steps, vec![7, 30]);
        assert!(s.candidates < 100, "{} candidates", s.candidates);
        assert!(seen.windows(2).all(|w| w[0].0 >= w[1].0 && w[0].1 < w[1].1), "progress shrinks: {seen:?}");
        // halves keep 7 or 30-31 apart; the fourth candidate drops 10..20
        let cut = shrink(steps, 4, fails, simpler, |_: &[u32], _| {});
        assert_eq!(cut.candidates, 4);
        assert_eq!(cut.steps.len(), 30);
    }

    // candidates side by side find the steps the serial shrink finds, in as many candidates
    // counted, whatever the width
    #[test]
    fn shrink_wide_finds_what_shrink_finds() {
        let steps: Vec<u32> = (0..40).collect();
        let fails = |h: &[u32]| h.contains(&7) && h.iter().any(|x| (30..=31).contains(x));
        let simpler = |x: &u32| if *x == 31 { vec![29, 30] } else { Vec::new() };
        let serial = shrink(steps.clone(), SHRINK_CANDIDATES, fails, simpler, |_: &[u32], _| {});
        for width in [2, 3, 16] {
            let first = |batch: &[Vec<u32>]| {
                assert!(batch.len() <= width);
                batch.iter().position(|h| fails(h))
            };
            let wide = shrink_by(steps.clone(), SHRINK_CANDIDATES, width, first, simpler, |_: &[u32], _| {});
            assert_eq!(wide, serial, "width {width}");
            // cut short, it stops where the serial shrink stops
            let cut = shrink_by(steps.clone(), 9, width, first, simpler, |_: &[u32], _| {});
            assert_eq!(cut, shrink(steps.clone(), 9, fails, simpler, |_: &[u32], _| {}), "width {width}, cut");
        }
        assert_eq!(shrink_wide(steps, SHRINK_CANDIDATES, fails, simpler, |_: &[u32], _| {}), serial);
    }

    // a failure's kind drops which node, list or id found it; a shrink keeps to the original's
    // Iterations' seeds never collide where `round * k + i`
    // does (a grid wider than k), nor with a run's own seed
    #[test]
    fn seed_at_gives_each_iteration_its_own_seed() {
        let mut seen = std::collections::BTreeSet::new();
        for s in 0..64u64 {
            assert!(seen.insert(seed_at(&[s])));
            for k in 0..64u64 {
                assert!(seen.insert(seed_at(&[s, k])), "{s} {k}");
            }
        }
        assert!((0..64u64).all(|s| !seen.contains(&s)), "a derived seed is a plain run's seed");
    }

    // kind: a candidate failing another check is not kept
    #[test]
    fn shrink_keeps_to_the_failures_kind() {
        assert_eq!(failure_class("node 2 reads thing 4 unlike the reference\n  left: 1"), "node # reads thing # unlike the reference");
        assert_eq!(failure_class("stuck at quiet (node, S): [(1, S(7a))]"), "stuck at quiet …: …");
        assert_ne!(failure_class("node 2 reads thing 4 unlike the reference"), failure_class("node 2 keeps 3 store entries"));
        // 7 alone fails one way, 7 with 30 another; the original fails the first way
        let replay = |h: &[u32], _: bool| {
            if h.contains(&7) && h.contains(&30) {
                panic!("node {} keeps entries", h.len());
            }
            if h.contains(&7) {
                panic!("node {} reads unlike the reference", h.len());
            }
        };
        let steps: Vec<u32> = (0..40).collect();
        let first = quiet_failure(|| replay(&steps, false)).expect("fails");
        assert_eq!(first.msg, "node 40 keeps entries");
        let s = shrink_failure(&first, steps.clone(), replay, |_| Vec::new()).expect("shrinks");
        assert_eq!(s.steps, vec![7, 30]);
        let steps: Vec<u32> = steps.into_iter().filter(|x| *x != 30).collect();
        let first = quiet_failure(|| replay(&steps, false)).expect("fails");
        let s = shrink_failure(&first, steps, replay, |_| Vec::new()).expect("shrinks");
        assert_eq!(s.steps, vec![7]);
    }

    // kind: two unwraps of one loop are two kinds, one unwrap failing at another step one; a
    // shrink from the second unwrap's failure never settles on the first's
    #[test]
    fn shrink_keeps_to_the_failures_site() {
        // 7 fails the first unwrap, 30 the second, each with the step it is at
        let replay = |h: &[u32], _: bool| {
            for (i, x) in h.iter().enumerate() {
                (if *x == 7 { Err(i) } else { Ok(()) }).unwrap();
                (if *x == 30 { Err(i) } else { Ok(()) }).unwrap();
            }
        };
        let second = |steps: &[u32]| quiet_failure(|| replay(steps, false)).expect("fails");
        assert_eq!(second(&[30]).msg, "called `Result::unwrap()` on an `Err` value: 0");
        assert_eq!(second(&[1, 30]).class(), second(&[30]).class(), "one unwrap at another step");
        assert_ne!(second(&[7]).class(), second(&[30]).class(), "two unwraps of one loop");
        // 30 comes first, so the run fails the second unwrap
        let steps: Vec<u32> = (0..40).rev().collect();
        let first = second(&steps);
        let s = shrink_failure(&first, steps, replay, |_| Vec::new()).expect("shrinks");
        assert_eq!(s.steps, vec![30]);
    }

    // a failure's site is where its panic was raised on this thread: a rethrow keeps it, a panic
    // caught and dropped before it gives way to it
    #[test]
    fn a_failure_is_where_its_panic_was_raised() {
        use std::panic::{catch_unwind, resume_unwind};
        // each failure's message is the line it was raised at
        let at_its_line = |f: Failure| assert!(f.at.starts_with(file!()) && f.at.ends_with(&format!(":{}", f.msg)), "{f:?}");
        // rethrown, as the sync harness's `capped` and `check` do
        at_its_line(quiet_failure(|| resume_unwind(catch_unwind(|| panic!("{}", line!())).unwrap_err())).expect("fails"));
        at_its_line(quiet_failure(|| {
            let _ = catch_unwind(|| panic!("dropped"));
            panic!("{}", line!())
        }).expect("fails"));
        // another thread's panic meanwhile is its own
        at_its_line(quiet_failure(|| {
            let _ = std::thread::spawn(|| panic!("another thread's")).join();
            panic!("{}", line!())
        }).expect("fails"));
    }

    // a failing script offers its shrink variable only where it shrinks
    #[test]
    fn a_script_offers_to_shrink_only_inside_shrinking() {
        let shown = || {
            let mut script = Script::new("k", "OSIS_SYNC_SHRINK", "replay()".into());
            script.push(1u8, String::new());
            script.to_string()
        };
        assert!(shown().starts_with("the run as a script (replay()):"), "{}", shown());
        let mut inside = String::new();
        shrinking::<u8>("OSIS_SYNC_SHRINK", || inside = shown(), |_, _| {}, |_| Vec::new(), &[]);
        assert!(inside.starts_with("the run as a script (replay(); OSIS_SYNC_SHRINK=1 shrinks it):"), "{inside}");
        assert!(!shown().contains("shrinks it"), "the offer outlives its shrinking");
    }
}

thread_local! {
    /// A shrink's replays print nothing (`shrinking`).
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The steps of the last run that panicked on this thread (`Script`).
    static FAILED: std::cell::RefCell<Option<Box<dyn std::any::Any>>> = std::cell::RefCell::new(None);
    /// Where this thread's last panic was raised (`panic_sites`).
    static PANIC_AT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// This thread runs inside `shrinking`: a failing script's message offers its variable.
    static SHRINKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A random run's steps as a script, each with what it did: printed as Rust, with the call that
/// replays it, when the run panics (notes/test-harnesses.md, Env vars and seeds). `kind` is the
/// step type's path (`use {kind}::*` makes the printed steps compile); `shrink_var` the variable
/// `shrinking` reads, offered only when the run is inside `shrinking`.
pub struct Script<A: std::fmt::Debug + Clone + 'static> {
    kind: &'static str,
    shrink_var: &'static str,
    replay: String,
    steps: Vec<(A, String)>,
}

impl<A: std::fmt::Debug + Clone + 'static> Script<A> {
    pub fn new(kind: &'static str, shrink_var: &'static str, replay: String) -> Self {
        Script { kind, shrink_var, replay, steps: Vec::new() }
    }

    /// Records step `a`, with a note of what it did (empty: none).
    pub fn push(&mut self, a: A, note: String) {
        self.steps.push((a, note));
    }

    /// Sets the note of the last step recorded (what it did, learned once it ran).
    pub fn note(&mut self, note: String) {
        if let Some(last) = self.steps.last_mut() {
            last.1 = note;
        }
    }
}

/// The script as printed on a panic: each step as Rust with its note, and the replay call.
impl<A: std::fmt::Debug + Clone + 'static> std::fmt::Display for Script<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let shrinks = SHRINKS.get().then(|| format!("{}=1 shrinks it", self.shrink_var));
        let about: Vec<&str> = [Some(self.replay.as_str()), shrinks.as_deref()].into_iter().flatten().filter(|x| !x.is_empty()).collect();
        let about = if about.is_empty() { String::new() } else { format!(" ({})", about.join("; ")) };
        writeln!(f, "the run as a script{about}:\nlet script = {{\n    use {}::*;\n    vec![", self.kind)?;
        for (a, note) in &self.steps {
            writeln!(f, "        {a:?},{}", if note.is_empty() { String::new() } else { format!(" // {note}") })?;
        }
        write!(f, "    ]\n}};")
    }
}

impl<A: std::fmt::Debug + Clone + 'static> Drop for Script<A> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        if !QUIET.get() {
            eprintln!("{self}");
        }
        let steps: Vec<A> = self.steps.iter().map(|x| x.0.clone()).collect();
        FAILED.set(Some(Box::new(steps)));
    }
}

/// Candidates one shrink tries (`shrink`) before it stops with the smallest failing run found.
/// Counted, not timed, so a shrink ends alike under any load. At 0 nothing shrinks (the original
/// run is printed); at infinity a shrink runs to its fixpoint, which for a long history whose
/// candidates each cost seconds is many minutes. 150 shrinks a 40-step history to a few steps in
/// about 100 (ddmin's halves, then single steps, then simpler forms).
pub const SHRINK_CANDIDATES: u64 = 150;

/// What `shrink` found: the smallest failing steps, and the candidates it tried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shrunk<A> {
    pub steps: Vec<A>,
    pub candidates: u64,
}

/// Shrinks `steps`, which `fails`, while it still fails, trying at most `budget` candidates:
/// chunks dropped ddmin-style (halves first, down to single steps, each size swept once while it
/// drops something), then each step replaced by a `simpler` form, to a fixpoint. `found` sees
/// each smaller failing run as it is found (a shrink cut short keeps its progress). Each candidate,
/// and the caller's run of what it returns, is a run of its own for `SEED_TIMEOUT_SECS` (`new_run`).
pub fn shrink<A: Clone>(steps: Vec<A>, budget: u64, mut fails: impl FnMut(&[A]) -> bool, simpler: impl Fn(&A) -> Vec<A>, found: impl FnMut(&[A], u64)) -> Shrunk<A> {
    let first = |batch: &[Vec<A>]| batch.iter().position(|h| {
        new_run();
        fails(h)
    });
    shrink_by(steps, budget, 1, first, simpler, found)
}

/// `shrink` with its candidates run side by side, a thread per core (`pooled_map`): the next
/// candidates of a sweep are tried together and the first that fails is kept, so the steps found
/// and the candidates counted are those `shrink` finds and counts, in a fraction of the wall
/// time: the candidates run past the one kept count for nothing. Each batch is a run for
/// `SEED_TIMEOUT_SECS`, counted on the caller's thread, which waits: a batch must end within it.
pub fn shrink_wide<A: Clone + Sync>(steps: Vec<A>, budget: u64, fails: impl Fn(&[A]) -> bool + Sync, simpler: impl Fn(&A) -> Vec<A>, found: impl FnMut(&[A], u64)) -> Shrunk<A> {
    let width = threads("OSIS_SEED_THREADS");
    let first = |batch: &[Vec<A>]| {
        new_run();
        let idx: Vec<u64> = (0..batch.len() as u64).collect();
        pooled_map(&idx, width, |k| batch.get(k as usize).is_some_and(|h| fails(h))).into_iter().position(|x| x)
    };
    shrink_by(steps, budget, width, first, simpler, found)
}

/// The shrink of `shrink` and `shrink_wide`: `first_failing` is given up to `width` candidates
/// in the order `shrink` tries them and answers the first that fails.
fn shrink_by<A: Clone>(mut steps: Vec<A>, budget: u64, width: usize, mut first_failing: impl FnMut(&[Vec<A>]) -> Option<usize>, simpler: impl Fn(&A) -> Vec<A>, mut found: impl FnMut(&[A], u64)) -> Shrunk<A> {
    let mut tried = 0u64;
    'fix: loop {
        let mut changed = false;
        let mut chunk = steps.len().div_ceil(2).max(1);
        loop {
            let mut i = 0;
            while i < steps.len() {
                let room = usize::try_from(budget - tried).unwrap_or(usize::MAX).min(width);
                if room == 0 {
                    break 'fix;
                }
                let batch: Vec<Vec<A>> = (i..steps.len()).step_by(chunk).take(room).map(|at| {
                    let mut fewer = steps.clone();
                    fewer.drain(at..(at + chunk).min(steps.len()));
                    fewer
                }).collect();
                match first_failing(&batch) {
                    Some(k) => {
                        tried += k as u64 + 1;
                        i += k * chunk;
                        steps = batch.into_iter().nth(k).expect("a candidate of the batch");
                        changed = true;
                        found(&steps, tried);
                    }
                    None => {
                        tried += batch.len() as u64;
                        i += batch.len() * chunk;
                    }
                }
            }
            if chunk == 1 {
                break;
            }
            chunk = chunk.div_ceil(2);
        }
        for i in 0..steps.len() {
            let Some(step) = steps.get(i) else { break };
            let mut forms = simpler(step).into_iter().map(|s| {
                let mut simple = steps.clone();
                if let Some(x) = simple.get_mut(i) {
                    *x = s;
                }
                simple
            }).collect::<Vec<_>>().into_iter().peekable();
            while forms.peek().is_some() {
                let room = usize::try_from(budget - tried).unwrap_or(usize::MAX).min(width);
                if room == 0 {
                    break 'fix;
                }
                let batch: Vec<Vec<A>> = forms.by_ref().take(room).collect();
                let first = first_failing(&batch);
                tried += first.map_or(batch.len(), |k| k + 1) as u64;
                if let Some(k) = first {
                    steps = batch.into_iter().nth(k).expect("a candidate of the batch");
                    changed = true;
                    found(&steps, tried);
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }
    new_run();
    Shrunk { steps, candidates: tried }
}

/// Whether this thread is replaying a shrink's candidate (`shrinking`): harnesses keep it quiet.
pub fn quiet() -> bool {
    QUIET.get()
}

/// A failure's kind: its message's first line with every word holding a digit as `#` and the
/// contents of each outermost bracket as `…`, so which node, thing, commit or list found it does
/// not count, only the check and what differed.
pub fn failure_class(msg: &str) -> String {
    let line = msg.lines().next().unwrap_or("");
    let mut out = String::new();
    let (mut depth, mut word) = (0usize, String::new());
    let flush = |out: &mut String, word: &mut String| {
        out.push_str(if word.chars().any(|c| c.is_ascii_digit()) { "#" } else { word });
        word.clear();
    };
    for c in line.chars() {
        match c {
            '(' | '[' | '{' => {
                flush(&mut out, &mut word);
                if depth == 0 {
                    out.push('…');
                }
                depth += 1;
            }
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            c if c.is_alphanumeric() || c == '_' => word.push(c),
            c => {
                flush(&mut out, &mut word);
                out.push(c);
            }
        }
    }
    flush(&mut out, &mut word);
    out
}

/// A replay of a shrunk script somewhere else (`shrinking`): its name and how it plays.
pub type Elsewhere<'a, A> = (&'a str, &'a dyn Fn(&[A]));

/// Runs `run`, which records its steps in a `Script<A>`; with `shrink_var` set nonzero, a failing
/// run's script is shrunk (`shrink_failure`), each smaller failing script printed as found, past
/// libtest's capture. Each of `elsewhere` (a name and a replay, such as the script on another
/// seed's world) then plays the shrunk script silent and once, and whether it fails the same way
/// is printed. Then the shrunk run is replayed with `replay(steps, true)` and fails as the
/// original failure, printing its script. A panic with no `Script` of `A` dropped while unwinding
/// (one after the run's script dropped) prints "not shrunk: no script recorded".
pub fn shrinking<A: std::fmt::Debug + Clone + 'static>(shrink_var: &str, run: impl FnOnce(), replay: impl Fn(&[A], bool), simpler: impl Fn(&A) -> Vec<A>, elsewhere: &[Elsewhere<'_, A>]) {
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    struct Inside(bool);
    impl Drop for Inside {
        fn drop(&mut self) {
            SHRINKS.set(self.0);
        }
    }
    let _inside = Inside(SHRINKS.replace(true));
    if !u64_var(shrink_var).is_some_and(|n| n != 0) {
        return run();
    }
    panic_sites();
    PANIC_AT.take();
    let Err(payload) = catch_unwind(AssertUnwindSafe(run)) else { return };
    let first = Failure::of(&*payload);
    let Some(steps) = FAILED.take().and_then(|b| b.downcast::<Vec<A>>().ok()).map(|b| *b) else {
        visible(true, "not shrunk: no script recorded");
        resume_unwind(payload)
    };
    let n = steps.len();
    let Some(shrunk) = shrink_failure(&first, steps, &replay, simpler) else { resume_unwind(payload) };
    let cut = if shrunk.candidates >= SHRINK_CANDIDATES { " (budget spent: SHRINK_CANDIDATES)" } else { "" };
    eprintln!("shrunk from {n} to {} steps in {} candidates{cut}", shrunk.steps.len(), shrunk.candidates);
    let same = same_failure(&first);
    for (name, play) in elsewhere {
        new_run();
        let outcome = match quiet_failure(|| play(&shrunk.steps)) {
            None => "passes".to_string(),
            Some(f) if same(&f) => "fails the same way".to_string(),
            Some(f) => format!("fails otherwise: {} at {}", f.msg.lines().next().unwrap_or(""), f.at),
        };
        eprintln!("the shrunk script on {name}: {outcome}");
    }
    eprintln!("the shrunk run:");
    new_run();
    replay(&shrunk.steps, true);
    resume_unwind(payload)
}

/// A caught panic: its message and where it was raised (`file:line`, as this thread's panic hook
/// saw it; rethrown by `resume_unwind`, its first raising's). A panic carried over from another
/// thread (a join's payload rethrown) has no site here: empty, or an earlier panic's caught on
/// this thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub msg: String,
    pub at: String,
}

impl Failure {
    /// The panic `p` just caught on this thread (`panic_sites` installed before it was raised).
    fn of(p: &(dyn std::any::Any + Send)) -> Failure {
        Failure { msg: panic_message(p).to_string(), at: PANIC_AT.take().unwrap_or_default() }
    }

    /// Its kind: where it was raised and its message's kind (`failure_class`), so two checks
    /// sharing a message (each bare `.unwrap()` of a loop) are two kinds, and one check failing
    /// at another step or on another node is one.
    pub fn class(&self) -> String {
        format!("{} at {}", failure_class(&self.msg), self.at)
    }
}

/// Installs, once for the process, the panic hook that records each panic's site on its thread
/// (`Failure`) and stays silent for quiet replays (`shrinking`).
fn panic_sites() {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // a panic while this thread's locals are torn down records nothing
            let _ = PANIC_AT.try_with(|at| *at.borrow_mut() = info.location().map(|l| format!("{}:{}", l.file(), l.line())));
            if !QUIET.get() {
                prev(info)
            }
        }));
    });
}

/// Whether a failure counts as the failure `first` again (`shrink_failure`): of its kind
/// (`Failure::class`), its message containing `OSIS_SHRINK_MATCH` when set, any with
/// `OSIS_SHRINK_ANY=1`.
fn same_failure(first: &Failure) -> impl Fn(&Failure) -> bool + use<> {
    let pattern = str_var("OSIS_SHRINK_MATCH");
    let any = u64_var("OSIS_SHRINK_ANY").is_some_and(|n| n != 0);
    let class = first.class();
    move |f: &Failure| match &pattern {
        Some(p) => f.msg.contains(p.as_str()),
        None => any || f.class() == class,
    }
}

/// `f` played silent (nothing printed, no script kept): its failure, if it panicked.
pub fn quiet_failure(f: impl FnOnce()) -> Option<Failure> {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    panic_sites();
    PANIC_AT.take();
    QUIET.set(true);
    let r = catch_unwind(AssertUnwindSafe(f));
    QUIET.set(false);
    FAILED.take();
    r.err().map(|p| Failure::of(&*p))
}

/// Shrinks `steps`, whose run failed as `first` (`shrink`, `SHRINK_CANDIDATES`), while
/// `replay(steps, false)` still fails the same way, each candidate replayed silent and once
/// (`false`: the replay may skip checks of the run itself, such as playing it twice). A candidate
/// fails the same way when its failure's kind is the original's (`Failure::class`: where it was
/// raised and its message's kind), so a seed failing one check never shrinks to another's; with
/// `OSIS_SHRINK_MATCH` set, when its message contains that text instead; with `OSIS_SHRINK_ANY=1`,
/// any panic. `None` when `first` does not contain `OSIS_SHRINK_MATCH` (said on stderr).
pub fn shrink_failure<A: std::fmt::Debug + Clone>(first: &Failure, steps: Vec<A>, replay: impl Fn(&[A], bool), simpler: impl Fn(&A) -> Vec<A>) -> Option<Shrunk<A>> {
    let pattern = str_var("OSIS_SHRINK_MATCH");
    let any = u64_var("OSIS_SHRINK_ANY").is_some_and(|n| n != 0);
    if pattern.as_ref().is_some_and(|p| !first.msg.contains(p.as_str())) {
        eprintln!("shrink: the failure does not contain OSIS_SHRINK_MATCH={pattern:?}; not shrunk");
        return None;
    }
    eprintln!("shrink: keeping to {}", pattern.as_ref().map_or(if any { "any failure".to_string() } else { format!("failures of the kind {:?}", first.class()) }, |p| format!("failures containing {p:?}")));
    let same = same_failure(first);
    let fails = |h: &[A]| quiet_failure(|| replay(h, false)).is_some_and(|f| same(&f));
    let found = |h: &[A], tried: u64| visible(true, &format!("shrink: {} steps fail after {tried} candidates: {h:?}", h.len()));
    Some(shrink(steps, SHRINK_CANDIDATES, fails, simpler, found))
}
