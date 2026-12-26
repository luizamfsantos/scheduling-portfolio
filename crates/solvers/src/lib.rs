//! Scheduling solvers. Without the `highs` feature this crate builds for wasm32:
//! callers supply the clock and the seed.
//!
//! Every solver returns at most [`MAX_FRAMES`] frames: the first incumbent, a
//! sample of the improvements, and a last frame holding the best solution and
//! the final counters (including `best_ms`, when that solution was found).

mod annealing;
mod frames;
mod grasp;
#[cfg(feature = "highs")]
mod highs;
mod incumbents;
mod problem;
mod rng;

#[cfg(feature = "highs")]
pub use crate::highs::highs;
pub use annealing::annealing;
pub use frames::MAX_FRAMES;
pub use grasp::grasp;
pub use incumbents::{Incumbents, Outcome};

/// Milliseconds since the solve started, supplied by the caller.
pub type Clock<'a> = &'a dyn Fn() -> u64;

#[derive(Debug, Clone, Copy)]
pub struct Params {
    pub seed: u64,
    /// Without a time limit the heuristics are deterministic for a given seed.
    pub time_limit_ms: Option<u64>,
    /// Schedule evaluations allowed to the heuristics. HiGHS ignores it.
    pub max_evaluations: u64,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            seed: 0,
            time_limit_ms: None,
            max_evaluations: 200_000,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Instance(#[from] scheduling_core::Error),
    #[error("solver failed: {0}")]
    Solver(String),
}
