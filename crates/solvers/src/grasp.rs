//! GRASP: greedy randomized construction followed by local search, repeated.

use scheduling_core::{Frame, Instance, JobId, Objective};

use crate::frames::{End, Recorder};
use crate::problem::{Problem, Scratch, move_job};
use crate::rng::Rng;
use crate::{Clock, Error, Params};

/// How far from the most urgent job a candidate may be, as a share of the range.
/// 1.0 draws from every ready job, so that restarts can reach any order.
const ALPHAS: [f64; 5] = [0.0, 0.1, 0.25, 0.5, 1.0];

/// Builds an order by repeatedly drawing from the most urgent ready jobs.
/// Urgency is the slack left if the job started as soon as its predecessors end.
fn construct(problem: &Problem, alpha: f64, rng: &mut Rng) -> Vec<JobId> {
    let jobs = problem.jobs();
    let mut waiting: Vec<usize> = problem.preds.iter().map(Vec::len).collect();
    let mut release = vec![0u64; jobs];
    let mut ready: Vec<JobId> = (0..jobs).filter(|&j| waiting[j] == 0).collect();
    let mut order = Vec::with_capacity(jobs);
    let mut candidates = Vec::with_capacity(jobs);
    while !ready.is_empty() {
        let slack = |j: JobId| problem.due[j] as f64 - (release[j] + problem.duration[j]) as f64;
        let (low, high) = ready.iter().fold((f64::MAX, f64::MIN), |(low, high), &j| {
            (low.min(slack(j)), high.max(slack(j)))
        });
        candidates.clear();
        candidates
            .extend((0..ready.len()).filter(|&i| slack(ready[i]) <= low + alpha * (high - low)));
        let job = ready.swap_remove(candidates[rng.below(candidates.len())]);
        order.push(job);
        for &after in &problem.succs[job] {
            release[after] = release[after].max(release[job] + problem.duration[job]);
            waiting[after] -= 1;
            if waiting[after] == 0 {
                ready.push(after);
            }
        }
    }
    order
}

pub fn grasp(instance: &Instance, params: &Params, clock: Clock) -> Result<Vec<Frame>, Error> {
    let problem = Problem::new(instance)?;
    let bound = problem.lower_bound();
    let jobs = problem.jobs();
    let mut rng = Rng::new(params.seed);
    let mut scratch = Scratch::default();
    let mut recorder = Recorder::new();
    let mut evaluations = 0;
    let mut restarts = 0;
    let out_of_time = || params.time_limit_ms.is_some_and(|limit| clock() >= limit);

    'restarts: loop {
        restarts += 1;
        let mut order = construct(&problem, ALPHAS[rng.below(ALPHAS.len())], &mut rng);
        let mut best: Objective = problem.evaluate(&order, &mut scratch);
        evaluations += 1;
        recorder.offer(&order, best, clock(), evaluations, bound.total_lateness);

        // First improvement over single-job moves, until none improves.
        let mut improved = jobs > 1;
        while improved {
            improved = false;
            for job in problem.random_order(&mut rng) {
                let from = order.iter().position(|&j| j == job).expect("job is listed");
                let (low, high) = problem.window(&order, from);
                for to in low..=high {
                    if to == from {
                        continue;
                    }
                    if evaluations >= params.max_evaluations
                        || recorder.best() <= bound
                        || (evaluations % 64 == 0 && out_of_time())
                    {
                        break 'restarts;
                    }
                    move_job(&mut order, from, to);
                    evaluations += 1;
                    let objective = problem.evaluate(&order, &mut scratch);
                    if objective < best {
                        best = objective;
                        improved = true;
                        recorder.offer(&order, best, clock(), evaluations, bound.total_lateness);
                        break;
                    }
                    move_job(&mut order, to, from);
                }
            }
        }
        if jobs <= 1
            || evaluations >= params.max_evaluations
            || recorder.best() <= bound
            || out_of_time()
        {
            break;
        }
    }

    let proven_optimal = recorder.best() <= bound;
    let mut frames = recorder.finish(
        &problem,
        "evaluations",
        End {
            time_ms: clock(),
            work: evaluations,
            bound: bound.total_lateness,
            proven_optimal,
        },
    )?;
    if let Some(last) = frames.last_mut() {
        last.counters.insert("restarts".into(), restarts);
    }
    Ok(frames)
}
