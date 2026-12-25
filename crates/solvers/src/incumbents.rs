//! Frames for solvers that work on start times rather than job orders.

use scheduling_core::{Frame, Instance};

use crate::Error;
use crate::frames::{End, Recorder};
use crate::problem::{Problem, Scratch};

/// Collects the incumbents of an exact solver and turns them into frames.
///
/// Jobs are assigned to workers in order of their start times, each as early as
/// possible, so no job ends later than the solver had it.
pub struct Incumbents<'a> {
    problem: Problem<'a>,
    recorder: Recorder,
    scratch: Scratch,
}

/// The state of a solver when it stopped.
pub struct Outcome {
    pub time_ms: u64,
    /// Search nodes, or whatever `work_name` counts.
    pub work: u64,
    /// Lower bound on total lateness. Ignored if `proven_optimal`.
    pub bound: u64,
    pub proven_optimal: bool,
}

impl<'a> Incumbents<'a> {
    pub fn new(instance: &'a Instance) -> Result<Self, Error> {
        Ok(Self {
            problem: Problem::new(instance)?,
            recorder: Recorder::new(),
            scratch: Scratch::default(),
        })
    }

    /// A lower bound on total lateness that needs no search.
    pub fn lateness_bound(&self) -> u64 {
        self.problem.lower_bound().total_lateness
    }

    /// A lower bound on makespan that needs no search.
    pub fn makespan_bound(&self) -> u64 {
        self.problem.lower_bound().makespan
    }

    /// Records a schedule, given as the start of every job, if it is the best.
    pub fn offer(&mut self, start: &[u64], time_ms: u64, work: u64, bound: u64) {
        let order = self.problem.order_by_start(start);
        let objective = self.problem.evaluate(&order, &mut self.scratch);
        self.recorder.offer(&order, objective, time_ms, work, bound);
    }

    /// At most [`crate::MAX_FRAMES`] frames; none if nothing was offered.
    pub fn finish(self, work_name: &str, outcome: Outcome) -> Result<Vec<Frame>, Error> {
        let bound = if outcome.proven_optimal {
            self.recorder.best().total_lateness
        } else {
            outcome.bound
        };
        let end = End {
            time_ms: outcome.time_ms,
            work: outcome.work,
            bound,
            proven_optimal: outcome.proven_optimal,
        };
        self.recorder.finish(&self.problem, work_name, end)
    }
}
