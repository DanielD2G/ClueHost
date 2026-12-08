//! Lightweight persistent worker pool for parallel video FEC and AEAD packet sealing.
//!
//! Workers park on a condvar when idle (0% idle CPU) and execute stack-scoped chunks
//! alongside the calling thread with zero per-frame allocations and zero thread spawns.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Condvar, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

struct Job {
    func: *const (dyn Fn(usize) + Sync),
    count: usize,
    next: AtomicUsize,
    remaining: AtomicUsize,
    panicked: std::sync::atomic::AtomicBool,
    done_lock: Mutex<()>,
    done_cvar: Condvar,
}

// SAFETY: `Job` is only shared with pool workers while the submitting thread
// blocks in `for_each` until `remaining == 0`, guaranteeing `func` outlives
// every worker access. `func` itself is `Sync`.
unsafe impl Send for Job {}
// SAFETY: Concurrent worker access to `Job` uses atomics (`next`, `remaining`,
// `panicked`), a `Mutex`/`Condvar` pair, and immutable reads of `count`/`func`.
unsafe impl Sync for Job {}

struct PoolState {
    generation: u64,
    job: *const Job,
}

// SAFETY: Access to `PoolState` is serialized by `Pool::lock`, and `job` is
// cleared before the submitting thread returns and drops the stack `Job`.
unsafe impl Send for PoolState {}

struct Pool {
    /// Number of background worker threads (calling thread participates too).
    workers: usize,
    /// Serializes concurrent callers so only one scoped job runs at a time.
    submit: Mutex<()>,
    lock: Mutex<PoolState>,
    wake: Condvar,
}

impl Pool {
    fn new() -> Self {
        let cores = thread::available_parallelism().map_or(2, usize::from);
        // Total concurrency 2..=4 (1 caller + 1..=3 persistent workers): enough to
        // saturate L2/L3 FEC + AES-GCM/ChaCha20 without competing with game threads.
        let total = (cores / 2).clamp(2, 4);
        let workers = total - 1;
        Self {
            workers,
            submit: Mutex::new(()),
            lock: Mutex::new(PoolState {
                generation: 0,
                job: std::ptr::null(),
            }),
            wake: Condvar::new(),
        }
    }

    fn worker_loop(&'static self) {
        let mut seen = 0u64;
        loop {
            let job_ptr = {
                let mut state = self.lock.lock().unwrap();
                while state.generation == seen || state.job.is_null() {
                    state = self.wake.wait(state).unwrap();
                }
                seen = state.generation;
                state.job
            };
            // SAFETY: The submitting thread keeps `Job` alive on its stack until
            // `remaining` reaches 0 (after we finish `run_job`).
            let job = unsafe { &*job_ptr };
            run_job(job);
            if job.remaining.fetch_sub(1, Ordering::AcqRel) == 1 {
                let _guard = job.done_lock.lock().unwrap();
                job.done_cvar.notify_one();
            }
        }
    }
}

#[inline]
fn run_job(job: &Job) {
    // SAFETY: `job.func` is valid for the duration of `for_each`.
    let func = unsafe { &*job.func };
    loop {
        let idx = job.next.fetch_add(1, Ordering::Relaxed);
        if idx >= job.count {
            break;
        }
        if catch_unwind(AssertUnwindSafe(|| func(idx))).is_err() {
            job.panicked.store(true, Ordering::Release);
        }
    }
}

fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| {
        let pool = Pool::new();
        // Spawn background workers once the `OnceLock` value is in place? Wait:
        // we cannot borrow `&'static Pool` inside `get_or_init`, so spawn lazily
        // via a second `OnceLock` below.
        pool
    })
}

fn ensure_workers() -> &'static Pool {
    static STARTED: OnceLock<()> = OnceLock::new();
    let p = pool();
    STARTED.get_or_init(|| {
        for i in 0..p.workers {
            let _ = thread::Builder::new()
                .name(format!("packet-worker-{i}"))
                .spawn(move || p.worker_loop());
        }
    });
    p
}

/// Total concurrency available to [`for_each`] (calling thread + persistent workers).
pub(crate) fn concurrency() -> usize {
    pool().workers + 1
}

/// Runs `f(0..count)` across the calling thread and persistent packet workers.
///
/// For `count <= 1`, runs inline with zero synchronization overhead.
pub(crate) fn for_each<F: Fn(usize) + Sync>(count: usize, f: F) {
    if count == 0 {
        return;
    }
    if count == 1 {
        f(0);
        return;
    }
    let p = ensure_workers();
    if p.workers == 0 {
        for i in 0..count {
            f(i);
        }
        return;
    }
    // Non-blocking try_lock: if another session thread is already using the pool,
    // fall back cleanly to inline execution instead of queueing behind it.
    let Ok(_submit) = p.submit.try_lock() else {
        for i in 0..count {
            f(i);
        }
        return;
    };

    let func_obj: &(dyn Fn(usize) + Sync) = &f;
    // SAFETY: Lifetime erasure is strictly bounded by `remaining == 0` wait below.
    let func_ptr: *const (dyn Fn(usize) + Sync) = unsafe {
        std::mem::transmute::<*const (dyn Fn(usize) + Sync), *const (dyn Fn(usize) + Sync)>(
            func_obj,
        )
    };

    let job = Job {
        func: func_ptr,
        count,
        next: AtomicUsize::new(0),
        remaining: AtomicUsize::new(p.workers),
        panicked: std::sync::atomic::AtomicBool::new(false),
        done_lock: Mutex::new(()),
        done_cvar: Condvar::new(),
    };

    {
        let mut state = p.lock.lock().unwrap();
        state.job = &job as *const Job;
        state.generation = state.generation.wrapping_add(1);
        p.wake.notify_all();
    }

    // Calling thread executes chunks alongside workers.
    run_job(&job);

    // Wait for all workers to finish before returning (and dropping `job`).
    // Brief spin avoids a kernel park when workers finish within a few microseconds.
    let mut spins = 0u32;
    while job.remaining.load(Ordering::Acquire) != 0 {
        if spins < 256 {
            std::hint::spin_loop();
            spins += 1;
        } else {
            let mut guard = job.done_lock.lock().unwrap();
            while job.remaining.load(Ordering::Acquire) != 0 {
                guard = job.done_cvar.wait(guard).unwrap();
            }
            break;
        }
    }

    {
        let mut state = p.lock.lock().unwrap();
        state.job = std::ptr::null();
    }

    assert!(
        !job.panicked.load(Ordering::Acquire),
        "packet worker panicked during parallel FEC/AEAD execution"
    );
}
