use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Error, decode};

/// Index of a job in [`Instance::jobs`].
pub type JobId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub duration: u32,
    pub due: u32,
}

/// `after` cannot start until `before` has finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Precedence {
    pub before: JobId,
    pub after: JobId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    /// Number of identical workers.
    pub workers: usize,
    pub jobs: Vec<Job>,
    #[serde(default)]
    pub precedences: Vec<Precedence>,
}

/// The jobs of each worker, in execution order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Solution {
    pub sequences: Vec<Vec<JobId>>,
}

/// Lower is better. The derived order is lexicographic: total lateness, then makespan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Objective {
    pub total_lateness: u64,
    pub makespan: u64,
}

/// A snapshot of a solver's incumbent, used as one step of the animation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    /// Milliseconds since the solve started.
    pub time_ms: u64,
    /// Total lateness of `solution`.
    pub objective: u64,
    pub makespan: u64,
    /// Lower bound on total lateness, if the solver proves one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<u64>,
    pub solution: Solution,
    /// Solver-specific statistics, such as iterations or accepted moves.
    #[serde(default)]
    pub counters: BTreeMap<String, u64>,
}

/// What a solve established about the instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SolveStatus {
    /// The last frame is proven optimal.
    Optimal,
    /// The last frame is a schedule that may not be optimal.
    Feasible,
    /// No schedule exists: the precedences form a cycle.
    Infeasible,
    /// The solve stopped without a schedule or a proof.
    Unknown,
}

/// Response of the API's solve endpoint. `frames` is empty exactly when the
/// status is infeasible or unknown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Solved {
    pub status: SolveStatus,
    pub frames: Vec<Frame>,
}

impl Frame {
    /// Builds a frame, computing `objective` and `makespan` from the solution.
    pub fn new(
        instance: &Instance,
        solution: Solution,
        time_ms: u64,
        bound: Option<u64>,
        counters: BTreeMap<String, u64>,
    ) -> Result<Self, Error> {
        let objective = decode(instance, &solution)?.objective;
        Ok(Self {
            time_ms,
            objective: objective.total_lateness,
            makespan: objective.makespan,
            bound,
            solution,
            counters,
        })
    }
}
