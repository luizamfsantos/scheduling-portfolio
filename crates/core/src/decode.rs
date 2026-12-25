use serde::{Deserialize, Serialize};

use crate::validate::precedence_edges;
use crate::{Error, Instance, JobId, Objective, Solution, validate_instance, validate_solution};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledJob {
    pub worker: usize,
    pub start: u64,
    pub end: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    /// Indexed by [`JobId`].
    pub jobs: Vec<ScheduledJob>,
    pub objective: Objective,
}

/// Validates the instance and solution, then starts every job as early as its
/// predecessors and its worker allow. Rejects deadlocks.
pub fn decode(instance: &Instance, solution: &Solution) -> Result<Schedule, Error> {
    validate_instance(instance)?;
    validate_solution(instance, solution)?;

    // Precedences plus "each job waits for the previous one on its worker".
    let mut edges = precedence_edges(instance);
    let mut worker_of = vec![0; instance.jobs.len()];
    for (worker, sequence) in solution.sequences.iter().enumerate() {
        for &job in sequence {
            worker_of[job] = worker;
        }
        edges.extend(sequence.windows(2).map(|pair| (pair[0], pair[1])));
    }

    // Kahn's algorithm: visit jobs in topological order, pushing end times forward.
    let jobs = instance.jobs.len();
    let mut successors = vec![Vec::new(); jobs];
    let mut waiting = vec![0usize; jobs];
    for &(from, to) in &edges {
        successors[from].push(to);
        waiting[to] += 1;
    }
    let mut ready: Vec<JobId> = (0..jobs).filter(|&j| waiting[j] == 0).collect();
    let mut start = vec![0u64; jobs];
    let mut visited = 0;
    let mut objective = Objective {
        total_lateness: 0,
        makespan: 0,
    };
    while let Some(job) = ready.pop() {
        visited += 1;
        let end = start[job] + u64::from(instance.jobs[job].duration);
        objective.total_lateness += end.saturating_sub(u64::from(instance.jobs[job].due));
        objective.makespan = objective.makespan.max(end);
        for &next in &successors[job] {
            start[next] = start[next].max(end);
            waiting[next] -= 1;
            if waiting[next] == 0 {
                ready.push(next);
            }
        }
    }
    if visited < jobs {
        let cycle = crate::find_cycle(jobs, &edges).expect("unvisited jobs imply a cycle");
        return Err(Error::Deadlock(cycle));
    }

    let jobs = (0..jobs)
        .map(|job| ScheduledJob {
            worker: worker_of[job],
            start: start[job],
            end: start[job] + u64::from(instance.jobs[job].duration),
        })
        .collect();
    Ok(Schedule { jobs, objective })
}
