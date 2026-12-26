//! Collects incumbents and turns a sample of them into core frames.

use std::collections::BTreeMap;

use scheduling_core::{Frame, Instance, JobId, Objective};

use crate::Error;
use crate::problem::Problem;

pub const MAX_FRAMES: usize = 10;

/// Incumbents kept while solving, before the final sampling.
const BUFFER: usize = 64;

struct Incumbent {
    time_ms: u64,
    work: u64,
    bound: u64,
    order: Vec<JobId>,
}

pub(crate) struct Recorder {
    kept: Vec<Incumbent>,
    best: Objective,
    best_ms: u64,
    found: u64,
}

impl Recorder {
    pub fn new() -> Self {
        Self {
            kept: Vec::new(),
            best: Objective {
                total_lateness: u64::MAX,
                makespan: u64::MAX,
            },
            best_ms: 0,
            found: 0,
        }
    }

    pub fn best(&self) -> Objective {
        self.best
    }

    /// Records `order` if it beats the best so far. `work` counts evaluations
    /// or search nodes.
    pub fn offer(
        &mut self,
        order: &[JobId],
        objective: Objective,
        time_ms: u64,
        work: u64,
        bound: u64,
    ) {
        if objective >= self.best {
            return;
        }
        self.best = objective;
        self.best_ms = time_ms;
        self.found += 1;
        if self.kept.len() == BUFFER {
            // Drop every other one, keeping the first and the latest.
            let mut i = 0;
            self.kept.retain(|_| {
                i += 1;
                i % 2 == 1 || i == BUFFER
            });
        }
        self.kept.push(Incumbent {
            time_ms,
            work,
            bound,
            order: order.to_vec(),
        });
    }

    /// Builds the frames. `end` describes the state when the solver stopped.
    pub fn finish(self, problem: &Problem, work_name: &str, end: End) -> Result<Vec<Frame>, Error> {
        let Some(best) = self.kept.last() else {
            return Ok(Vec::new());
        };
        let instance: &Instance = problem.instance;
        let frame = |i: &Incumbent, time_ms, bound, counters| {
            Frame::new(
                instance,
                problem.solution(&i.order),
                time_ms,
                Some(bound),
                counters,
            )
        };
        let counters = |work: u64| BTreeMap::from([(work_name.to_string(), work)]);

        // The last kept incumbent is shown by the last frame. The first one is
        // always shown when it was found, even if nothing ever beat it.
        let earlier = self.kept.len() - 1;
        let shown = earlier.clamp(1, MAX_FRAMES - 1);
        let mut frames = Vec::with_capacity(shown + 1);
        for k in 0..shown {
            // Evenly spaced over the earlier incumbents, starting at the first.
            let i = &self.kept[k * earlier / shown];
            frames.push(frame(i, i.time_ms, i.bound, counters(i.work))?);
        }
        let mut last = counters(end.work);
        last.insert("best_ms".into(), self.best_ms);
        last.insert("incumbents".into(), self.found);
        last.insert("proven_optimal".into(), u64::from(end.proven_optimal));
        frames.push(frame(best, end.time_ms, end.bound, last)?);
        Ok(frames)
    }
}

pub(crate) struct End {
    pub time_ms: u64,
    pub work: u64,
    pub bound: u64,
    pub proven_optimal: bool,
}
