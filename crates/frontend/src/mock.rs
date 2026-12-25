//! Stand-in solvers until `scheduling-solvers` and the API exist.
//!
//! They are small but real searches: every frame is decoded by `scheduling-core`.
//! They are not tuned and say nothing about how the real solvers will perform.

use std::collections::BTreeMap;

use scheduling_core::{Error, Frame, Instance, JobId, Objective, Solution, decode};

/// Xorshift generator; the seed comes from the caller.
struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn chance(&mut self, p: f64) -> bool {
        (self.below(1 << 20) as f64) < p * f64::from(1 << 20)
    }
}

/// List scheduling: repeatedly picks one of the `choices` ready jobs that rank
/// best by `key` and appends it to the worker that becomes free first.
fn construct(
    instance: &Instance,
    key: impl Fn(JobId) -> i64,
    choices: usize,
    random: &mut Random,
) -> Solution {
    let jobs = instance.jobs.len();
    let mut sequences = vec![Vec::new(); instance.workers];
    let mut free = vec![0u64; instance.workers];
    let mut end = vec![None::<u64>; jobs];
    let released = |job: JobId, end: &[Option<u64>]| {
        instance
            .precedences
            .iter()
            .filter(|p| p.after == job)
            .try_fold(0, |latest, p| end[p.before].map(|e| e.max(latest)))
    };
    for _ in 0..jobs {
        let mut ready: Vec<(JobId, u64)> = (0..jobs)
            .filter(|&j| end[j].is_none())
            .filter_map(|j| released(j, &end).map(|r| (j, r)))
            .collect();
        ready.sort_by_key(|&(j, _)| (key(j), j));
        let (job, release) = ready[random.below(choices.min(ready.len()))];
        let worker = (0..instance.workers)
            .min_by_key(|&w| free[w])
            .expect("instance has a worker");
        free[worker] = free[worker].max(release) + u64::from(instance.jobs[job].duration);
        end[job] = Some(free[worker]);
        sequences[worker].push(job);
    }
    Solution { sequences }
}

/// A deliberately poor start (latest due first), so there is something to improve.
fn poor_start(instance: &Instance, random: &mut Random) -> Solution {
    construct(instance, |j| -i64::from(instance.jobs[j].due), 1, random)
}

/// Moves one job to a random position on a random worker.
fn neighbor(solution: &Solution, jobs: usize, random: &mut Random) -> Solution {
    let mut next = solution.clone();
    let job = random.below(jobs);
    for sequence in &mut next.sequences {
        sequence.retain(|&j| j != job);
    }
    let worker = random.below(next.sequences.len());
    let position = random.below(next.sequences[worker].len() + 1);
    next.sequences[worker].insert(position, job);
    next
}

fn cost(objective: Objective) -> f64 {
    objective.total_lateness as f64 * 1000.0 + objective.makespan as f64
}

/// Keeps the best solution and reports each improvement as a frame.
struct Incumbent<'a> {
    instance: &'a Instance,
    best: Objective,
    solution: Solution,
    clock: &'a dyn Fn() -> u64,
    emit: &'a mut dyn FnMut(Frame),
}

impl<'a> Incumbent<'a> {
    fn new(
        instance: &'a Instance,
        solution: Solution,
        clock: &'a dyn Fn() -> u64,
        emit: &'a mut dyn FnMut(Frame),
    ) -> Result<Self, Error> {
        let best = decode(instance, &solution)?.objective;
        let mut incumbent = Self {
            instance,
            best,
            solution,
            clock,
            emit,
        };
        incumbent.report(None, &[("iterations", 0)])?;
        Ok(incumbent)
    }

    fn report(&mut self, bound: Option<u64>, counters: &[(&str, u64)]) -> Result<(), Error> {
        let counters: BTreeMap<String, u64> = counters
            .iter()
            .map(|&(name, value)| (name.to_string(), value))
            .collect();
        let frame = Frame::new(
            self.instance,
            self.solution.clone(),
            (self.clock)(),
            bound,
            counters,
        )?;
        (self.emit)(frame);
        Ok(())
    }

    fn offer(
        &mut self,
        solution: &Solution,
        objective: Objective,
        counters: &[(&str, u64)],
    ) -> Result<(), Error> {
        if objective < self.best {
            self.best = objective;
            self.solution = solution.clone();
            self.report(None, counters)?;
        }
        Ok(())
    }
}

const ITERATIONS: u64 = 4000;

pub fn annealing(
    instance: &Instance,
    seed: u64,
    clock: &dyn Fn() -> u64,
    emit: &mut dyn FnMut(Frame),
) -> Result<(), Error> {
    let mut random = Random::new(seed);
    let start = poor_start(instance, &mut random);
    let mut current = start.clone();
    let mut current_cost = cost(decode(instance, &start)?.objective);
    let mut incumbent = Incumbent::new(instance, start, clock, emit)?;
    let mut accepted = 0;
    let mut temperature = 5000.0;
    for iteration in 1..=ITERATIONS {
        temperature *= 0.998;
        let candidate = neighbor(&current, instance.jobs.len(), &mut random);
        // Deadlocked worker orders are rejected by the decoder.
        let Ok(schedule) = decode(instance, &candidate) else {
            continue;
        };
        let worse = cost(schedule.objective) - current_cost;
        if worse <= 0.0 || random.chance((-worse / temperature).exp()) {
            accepted += 1;
            current_cost += worse;
            current = candidate;
            incumbent.offer(
                &current,
                schedule.objective,
                &[("iterations", iteration), ("accepted", accepted)],
            )?;
        }
    }
    incumbent.report(None, &[("iterations", ITERATIONS), ("accepted", accepted)])
}

pub fn grasp(
    instance: &Instance,
    seed: u64,
    clock: &dyn Fn() -> u64,
    emit: &mut dyn FnMut(Frame),
) -> Result<(), Error> {
    const STARTS: u64 = 40;
    let mut random = Random::new(seed);
    let start = poor_start(instance, &mut random);
    let mut incumbent = Incumbent::new(instance, start, clock, emit)?;
    let mut iterations = 0;
    for restart in 1..=STARTS {
        let mut current = construct(
            instance,
            |j| i64::from(instance.jobs[j].due),
            3,
            &mut random,
        );
        let mut best = decode(instance, &current)?.objective;
        for _ in 0..ITERATIONS / STARTS {
            iterations += 1;
            let candidate = neighbor(&current, instance.jobs.len(), &mut random);
            if let Ok(schedule) = decode(instance, &candidate)
                && schedule.objective < best
            {
                best = schedule.objective;
                current = candidate;
            }
        }
        incumbent.offer(
            &current,
            best,
            &[("restarts", restart), ("iterations", iterations)],
        )?;
    }
    incumbent.report(None, &[("restarts", STARTS), ("iterations", iterations)])
}

/// Total lateness that no schedule can avoid: each job's longest chain of
/// predecessors, ignoring the number of workers.
fn lower_bound(instance: &Instance) -> u64 {
    let mut finish: Vec<u64> = instance
        .jobs
        .iter()
        .map(|j| u64::from(j.duration))
        .collect();
    for _ in 0..instance.jobs.len() {
        for p in &instance.precedences {
            let through = finish[p.before] + u64::from(instance.jobs[p.after].duration);
            finish[p.after] = finish[p.after].max(through);
        }
    }
    finish
        .iter()
        .zip(&instance.jobs)
        .map(|(&end, job)| end.saturating_sub(u64::from(job.due)))
        .sum()
}

/// Stands in for the HiGHS endpoint: annealing frames with a simple bound.
pub fn highs(instance: &Instance) -> Result<Vec<Frame>, Error> {
    let mut frames = Vec::new();
    annealing(instance, 1, &|| 0, &mut |f| frames.push(f))?;
    let bound = lower_bound(instance);
    for frame in &mut frames {
        frame.bound = Some(bound);
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::verify;

    fn sample() -> Instance {
        serde_json::from_str(include_str!("../../../data/sample.json")).unwrap()
    }

    #[test]
    fn solvers_emit_valid_improving_frames() {
        for solver in [annealing, grasp] {
            let instance = sample();
            let mut frames = Vec::new();
            solver(&instance, 7, &|| 0, &mut |f| frames.push(f)).unwrap();
            verify(&instance, &frames).unwrap();
            let objectives: Vec<_> = frames.iter().map(|f| (f.objective, f.makespan)).collect();
            assert!(objectives.windows(2).all(|w| w[1] <= w[0]));
            assert!(objectives.last() < objectives.first());
        }
    }
}
