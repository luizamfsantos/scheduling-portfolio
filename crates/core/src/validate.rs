use petgraph::algo::tarjan_scc;
use petgraph::graph::{DiGraph, NodeIndex};

use crate::{Instance, JobId, Solution};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("instance has no workers")]
    NoWorkers,
    #[error("unknown job {0}")]
    UnknownJob(JobId),
    #[error("precedence cycle through jobs {0:?}")]
    PrecedenceCycle(Vec<JobId>),
    #[error("solution has {found} worker sequences, expected {expected}")]
    WorkerCount { expected: usize, found: usize },
    #[error("job {0} is scheduled more than once")]
    DuplicateJob(JobId),
    #[error("job {0} is not scheduled")]
    MissingJob(JobId),
    #[error("deadlock: worker orders and precedences form a cycle through jobs {0:?}")]
    Deadlock(Vec<JobId>),
}

/// Returns the jobs of one cycle in the graph of `edges` over `0..jobs`, in edge
/// order (the last job has an edge back to the first), or `None` if acyclic.
///
/// # Panics
///
/// If an edge refers to a job outside `0..jobs`.
pub fn find_cycle(jobs: usize, edges: &[(JobId, JobId)]) -> Option<Vec<JobId>> {
    let mut graph = DiGraph::<(), ()>::new();
    for _ in 0..jobs {
        graph.add_node(());
    }
    for &(from, to) in edges {
        graph.add_edge(NodeIndex::new(from), NodeIndex::new(to), ());
    }

    // A cycle exists iff some strongly connected component has an internal edge.
    for component in tarjan_scc(&graph) {
        let start = component[0];
        if component.len() == 1 && !graph.contains_edge(start, start) {
            continue;
        }
        let mut in_component = vec![false; jobs];
        for node in &component {
            in_component[node.index()] = true;
        }
        // Every node here has a successor in the component, so walking
        // successors must eventually revisit a node.
        let mut position = vec![None; jobs];
        let mut path = Vec::new();
        let mut node = start;
        loop {
            if let Some(first) = position[node.index()] {
                return Some(path.split_off(first));
            }
            position[node.index()] = Some(path.len());
            path.push(node.index());
            node = graph
                .neighbors(node)
                .find(|next| in_component[next.index()])
                .expect("strongly connected node has a successor");
        }
    }
    None
}

pub(crate) fn precedence_edges(instance: &Instance) -> Vec<(JobId, JobId)> {
    instance
        .precedences
        .iter()
        .map(|p| (p.before, p.after))
        .collect()
}

/// Checks that there is a worker, that precedences refer to existing jobs and
/// that they are acyclic.
pub fn validate_instance(instance: &Instance) -> Result<(), Error> {
    if instance.workers == 0 {
        return Err(Error::NoWorkers);
    }
    let jobs = instance.jobs.len();
    for p in &instance.precedences {
        if let Some(job) = [p.before, p.after].into_iter().find(|&j| j >= jobs) {
            return Err(Error::UnknownJob(job));
        }
    }
    match find_cycle(jobs, &precedence_edges(instance)) {
        Some(cycle) => Err(Error::PrecedenceCycle(cycle)),
        None => Ok(()),
    }
}

/// Checks that the solution has one sequence per worker and schedules every job
/// exactly once. Deadlocks are detected by [`crate::decode`].
pub fn validate_solution(instance: &Instance, solution: &Solution) -> Result<(), Error> {
    if solution.sequences.len() != instance.workers {
        return Err(Error::WorkerCount {
            expected: instance.workers,
            found: solution.sequences.len(),
        });
    }
    let mut seen = vec![false; instance.jobs.len()];
    for &job in solution.sequences.iter().flatten() {
        match seen.get_mut(job) {
            None => return Err(Error::UnknownJob(job)),
            Some(true) => return Err(Error::DuplicateJob(job)),
            Some(slot) => *slot = true,
        }
    }
    match seen.iter().position(|&s| !s) {
        Some(job) => Err(Error::MissingJob(job)),
        None => Ok(()),
    }
}
