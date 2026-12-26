//! Precomputed graph data and the list-scheduling evaluator.
//!
//! Solvers search over precedence-feasible job orders. Each job of an order
//! starts as early as its predecessors and the workers allow. Such orders never
//! deadlock, and for this objective some order is optimal: listing the jobs of
//! an optimal schedule by start time never delays any of them.

use scheduling_core::{Error, Instance, JobId, Objective, Solution, validate_instance};

use crate::rng::Rng;

pub(crate) struct Problem<'a> {
    pub instance: &'a Instance,
    pub duration: Vec<u64>,
    pub due: Vec<u64>,
    pub preds: Vec<Vec<JobId>>,
    pub succs: Vec<Vec<JobId>>,
    /// One topological order.
    pub topological: Vec<JobId>,
    /// Earliest start, ignoring the number of workers.
    pub head: Vec<u64>,
    /// Longest chain of successors after the job, ignoring the number of workers.
    pub tail: Vec<u64>,
}

/// Reusable buffers for [`Problem::evaluate`].
#[derive(Default)]
pub(crate) struct Scratch {
    free: Vec<u64>,
    end: Vec<u64>,
}

impl<'a> Problem<'a> {
    pub fn new(instance: &'a Instance) -> Result<Self, Error> {
        validate_instance(instance)?;
        let jobs = instance.jobs.len();
        let mut preds = vec![Vec::new(); jobs];
        let mut succs = vec![Vec::new(); jobs];
        for p in &instance.precedences {
            preds[p.after].push(p.before);
            succs[p.before].push(p.after);
        }
        let mut waiting: Vec<usize> = preds.iter().map(Vec::len).collect();
        let mut topological: Vec<JobId> = (0..jobs).filter(|&j| waiting[j] == 0).collect();
        let mut next = 0;
        while let Some(&job) = topological.get(next) {
            next += 1;
            for &after in &succs[job] {
                waiting[after] -= 1;
                if waiting[after] == 0 {
                    topological.push(after);
                }
            }
        }
        let duration: Vec<u64> = instance
            .jobs
            .iter()
            .map(|j| u64::from(j.duration))
            .collect();
        let due = instance.jobs.iter().map(|j| u64::from(j.due)).collect();
        let mut head = vec![0; jobs];
        for &job in &topological {
            head[job] = preds[job]
                .iter()
                .map(|&p| head[p] + duration[p])
                .max()
                .unwrap_or(0);
        }
        let mut tail = vec![0; jobs];
        for &job in topological.iter().rev() {
            tail[job] = succs[job]
                .iter()
                .map(|&s| tail[s] + duration[s])
                .max()
                .unwrap_or(0);
        }
        Ok(Self {
            instance,
            duration,
            due,
            preds,
            succs,
            topological,
            head,
            tail,
        })
    }

    pub fn jobs(&self) -> usize {
        self.duration.len()
    }

    /// Workers that can ever be busy. More workers than jobs stay idle.
    fn usable_workers(&self) -> usize {
        self.instance.workers.min(self.jobs().max(1))
    }

    /// Schedules `order`, calling `place(job, worker)` for each job.
    fn schedule(
        &self,
        order: &[JobId],
        scratch: &mut Scratch,
        mut place: impl FnMut(JobId, usize),
    ) -> Objective {
        let Scratch { free, end } = scratch;
        free.clear();
        free.resize(self.usable_workers(), 0);
        end.clear();
        end.resize(self.jobs(), 0);
        let mut objective = Objective {
            total_lateness: 0,
            makespan: 0,
        };
        for &job in order {
            let ready = self.preds[job].iter().map(|&p| end[p]).max().unwrap_or(0);
            let earliest = free.iter().copied().min().expect("there is a worker");
            let start = ready.max(earliest);
            // Among the workers free by then, take the one freed last, which
            // leaves the earlier gaps to later jobs.
            let mut worker = 0;
            let mut best = None;
            for (w, &f) in free.iter().enumerate() {
                if f <= start && best.is_none_or(|b| f > b) {
                    (worker, best) = (w, Some(f));
                }
            }
            end[job] = start + self.duration[job];
            free[worker] = end[job];
            objective.total_lateness += end[job].saturating_sub(self.due[job]);
            objective.makespan = objective.makespan.max(end[job]);
            place(job, worker);
        }
        objective
    }

    pub fn evaluate(&self, order: &[JobId], scratch: &mut Scratch) -> Objective {
        self.schedule(order, scratch, |_, _| {})
    }

    /// The jobs by start time. Ties, which only jobs of no duration can cause
    /// between a job and its successor, follow the precedences.
    pub fn order_by_start(&self, start: &[u64]) -> Vec<JobId> {
        let mut rank = vec![0; self.jobs()];
        for (i, &job) in self.topological.iter().enumerate() {
            rank[job] = i;
        }
        let mut order: Vec<JobId> = (0..self.jobs()).collect();
        order.sort_by_key(|&j| (start[j], start[j] + self.duration[j], rank[j]));
        order
    }

    pub fn solution(&self, order: &[JobId]) -> Solution {
        let mut sequences = vec![Vec::new(); self.instance.workers];
        self.schedule(order, &mut Scratch::default(), |job, worker| {
            sequences[worker].push(job);
        });
        Solution { sequences }
    }

    /// A random precedence-feasible order.
    pub fn random_order(&self, rng: &mut Rng) -> Vec<JobId> {
        let mut waiting: Vec<usize> = self.preds.iter().map(Vec::len).collect();
        let mut ready: Vec<JobId> = (0..self.jobs()).filter(|&j| waiting[j] == 0).collect();
        let mut order = Vec::with_capacity(self.jobs());
        while !ready.is_empty() {
            let job = ready.swap_remove(rng.below(ready.len()));
            order.push(job);
            for &after in &self.succs[job] {
                waiting[after] -= 1;
                if waiting[after] == 0 {
                    ready.push(after);
                }
            }
        }
        order
    }

    /// Positions the job at `from` can move to without breaking a precedence,
    /// as indices after removing it.
    pub fn window(&self, order: &[JobId], from: usize) -> (usize, usize) {
        let job = order[from];
        let low = order[..from]
            .iter()
            .rposition(|j| self.preds[job].contains(j))
            .map_or(0, |i| i + 1);
        let high = order[from + 1..]
            .iter()
            .position(|j| self.succs[job].contains(j))
            .map_or(order.len() - 1, |i| from + i);
        (low, high)
    }

    /// Lower bounds on total lateness and on makespan.
    pub fn lower_bound(&self) -> Objective {
        let jobs = self.jobs();
        let workers = self.instance.workers as u64;
        let chains: u64 = (0..jobs)
            .map(|j| (self.head[j] + self.duration[j]).saturating_sub(self.due[j]))
            .sum();
        // The k-th completion is no earlier than the k shortest jobs spread
        // evenly, nor than the k-th shortest job. Matching these with the due
        // times in order can only underestimate the lateness.
        let mut durations = self.duration.clone();
        durations.sort_unstable();
        let mut dues = self.due.clone();
        dues.sort_unstable();
        let mut work = 0;
        let capacity: u64 = durations
            .iter()
            .zip(&dues)
            .map(|(&p, &due)| {
                work += p;
                work.div_ceil(workers).max(p).saturating_sub(due)
            })
            .sum();
        let chain = (0..jobs)
            .map(|j| self.head[j] + self.duration[j] + self.tail[j])
            .max()
            .unwrap_or(0);
        Objective {
            total_lateness: chains.max(capacity),
            makespan: chain.max(work.div_ceil(workers)),
        }
    }
}

pub(crate) fn move_job(order: &mut [JobId], from: usize, to: usize) {
    if from < to {
        order[from..=to].rotate_left(1);
    } else {
        order[to..=from].rotate_right(1);
    }
}
