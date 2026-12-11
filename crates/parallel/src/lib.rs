//! The single place that decides how many worker threads StokesFOAM's data-parallel work uses.
//!
//! Every CPU-bound loop that runs under `rayon` (STL parsing and welding, watertight checks,
//! field statistics, viewport vertex building, …) goes through this crate, so the budget is one
//! decision and the UI keeps a core to itself (BAS-08: UI frame time under 50 ms while import,
//! meshing and solving run).
//!
//! **Thread count.** `STOKESFOAM_THREADS` (a positive integer) sets it; without it, it is the
//! number of logical cores minus one, never below 1. An unparsable or zero value is ignored
//! (the default applies) so a typo cannot stop the application from starting.
//!
//! **Pool.** Work runs on one dedicated pool of that size (`install`), never on rayon's global
//! pool, which would use every core. Small inputs stay on the calling thread (`worth_parallel`):
//! a pool hop costs more than a few thousand cheap iterations.
//!
//! `rayon` is re-exported so the other crates depend on this one only and cannot drift to a
//! different thread budget by accident.

use std::sync::OnceLock;

pub use rayon;
pub use rayon::prelude;

/// The environment variable that overrides the worker-thread count.
pub const THREADS_ENV: &str = "STOKESFOAM_THREADS";

/// Below this many elements a loop runs on the calling thread: the hop to the pool costs more
/// than the loop saves. Per-element cost varies, so callers with heavy elements (a BVH query, a
/// file parse) pass their own, smaller threshold to `worth_parallel_over`.
pub const MIN_PARALLEL_ELEMENTS: usize = 16 * 1024;

/// What `STOKESFOAM_THREADS` and `logical_cores` give: the override when it is a positive
/// integer, else the logical core count minus one, never below 1.
pub fn resolve_thread_count(env_value: Option<&str>, logical_cores: usize) -> usize {
    env_value
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n >= 1)
        .unwrap_or_else(|| logical_cores.saturating_sub(1).max(1))
}

/// The number of worker threads data-parallel work may use (fixed for the process lifetime).
pub fn thread_count() -> usize {
    static COUNT: OnceLock<usize> = OnceLock::new();
    *COUNT.get_or_init(|| {
        let logical = std::thread::available_parallelism().map_or(1, |n| n.get());
        resolve_thread_count(std::env::var(THREADS_ENV).ok().as_deref(), logical)
    })
}

fn pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    POOL.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(thread_count())
            .thread_name(|i| format!("stokesfoam-par-{i}"))
            .build()
            .expect("the worker pool could not be created")
    })
}

/// Runs `op` on the worker pool (so every `par_iter` inside it uses `thread_count()` threads)
/// and returns its result. Blocks the caller until `op` is done.
///
/// Called from a thread that already belongs to a pool (a nested call, or work started by
/// `install_with_threads`), `op` runs right there, on that pool: a hop to another pool would
/// only add a context switch, and it would break `install_with_threads`' promise.
pub fn install<R: Send>(op: impl FnOnce() -> R + Send) -> R {
    if rayon::current_thread_index().is_some() {
        return op();
    }
    pool().install(op)
}

/// Runs `op` on a new pool of exactly `threads` workers (at least 1): every `install`,
/// `worth_parallel` and `balanced_chunk_len` inside it sees that count instead of
/// `thread_count()`. For tests that check a result does not depend on the thread count (one
/// worker against several), and for benchmarks; the application itself uses `install`.
pub fn install_with_threads<R: Send>(threads: usize, op: impl FnOnce() -> R + Send) -> R {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .thread_name(|i| format!("stokesfoam-test-par-{i}"))
        .build()
        .expect("a worker pool could not be created")
        .install(op)
}

/// The worker count the current call should plan for: the size of the pool the calling thread
/// belongs to (inside `install` or `install_with_threads`), else `thread_count()`.
pub fn effective_thread_count() -> usize {
    if rayon::current_thread_index().is_some() {
        rayon::current_num_threads()
    } else {
        thread_count()
    }
}

/// Whether a loop over `len` cheap elements should run in parallel.
pub fn worth_parallel(len: usize) -> bool {
    worth_parallel_over(len, MIN_PARALLEL_ELEMENTS)
}

/// Whether a loop over `len` elements should run in parallel, given the loop's own minimum.
pub fn worth_parallel_over(len: usize, min_elements: usize) -> bool {
    effective_thread_count() > 1 && len >= min_elements
}

/// A chunk length that gives each worker several chunks (load balancing) but never fewer than
/// `min_chunk` elements, for splitting `len` elements. The result depends on `thread_count()`:
/// use it only where chunk boundaries cannot change the result (not for floating-point sums —
/// those use a fixed chunk length so the sum is the same on every machine).
pub fn balanced_chunk_len(len: usize, min_chunk: usize) -> usize {
    (len / (effective_thread_count() * 4)).max(min_chunk).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_is_logical_cores_minus_one_and_at_least_one() {
        assert_eq!(resolve_thread_count(None, 8), 7);
        assert_eq!(resolve_thread_count(None, 2), 1);
        assert_eq!(resolve_thread_count(None, 1), 1);
        assert_eq!(resolve_thread_count(None, 0), 1);
    }

    #[test]
    fn test_env_override_wins_when_it_is_a_positive_integer() {
        assert_eq!(resolve_thread_count(Some("3"), 8), 3);
        assert_eq!(resolve_thread_count(Some(" 12 "), 8), 12);
        assert_eq!(resolve_thread_count(Some("1"), 64), 1);
    }

    #[test]
    fn test_bad_env_values_fall_back_to_the_default() {
        for bad in ["", "0", "-2", "many", "2.5"] {
            assert_eq!(resolve_thread_count(Some(bad), 8), 7, "value {bad:?}");
        }
    }

    #[test]
    fn test_install_runs_on_the_pool_with_the_configured_size() {
        let seen = install(rayon::current_num_threads);
        assert_eq!(seen, thread_count());
        let sum: u64 = install(|| {
            use rayon::prelude::*;
            (0..10_000u64).into_par_iter().sum()
        });
        assert_eq!(sum, 49_995_000);
    }

    #[test]
    fn test_install_with_threads_sets_the_count_seen_inside() {
        for threads in [1, 3] {
            let (seen, effective, nested, worth) = install_with_threads(threads, || {
                (
                    rayon::current_num_threads(),
                    effective_thread_count(),
                    // A nested `install` stays on the same pool.
                    install(rayon::current_num_threads),
                    worth_parallel(1 << 20),
                )
            });
            assert_eq!(seen, threads);
            assert_eq!(effective, threads);
            assert_eq!(nested, threads);
            assert_eq!(worth, threads > 1);
        }
    }

    #[test]
    fn test_small_inputs_stay_serial() {
        assert!(!worth_parallel(10));
        assert!(!worth_parallel_over(100, 1_000));
    }

    #[test]
    fn test_balanced_chunk_len_is_never_zero() {
        assert!(balanced_chunk_len(0, 1) >= 1);
        assert!(balanced_chunk_len(1_000_000, 4096) >= 4096);
    }
}
