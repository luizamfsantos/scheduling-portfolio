//! Simulated annealing over job orders: move one job, keep or undo.

use scheduling_core::{Frame, Instance, Objective};

use crate::frames::{End, Recorder};
use crate::problem::{Problem, Scratch, move_job};
use crate::rng::Rng;
use crate::{Clock, Error, Params};

/// Temperature at the end, in units of total lateness.
const FINAL_TEMPERATURE: f64 = 0.05;
/// Weight of one unit of makespan against one unit of total lateness.
const MAKESPAN_WEIGHT: f64 = 0.01;

fn energy(o: Objective) -> f64 {
    o.total_lateness as f64 + MAKESPAN_WEIGHT * o.makespan as f64
}

pub fn annealing(instance: &Instance, params: &Params, clock: Clock) -> Result<Vec<Frame>, Error> {
    let problem = Problem::new(instance)?;
    let bound = problem.lower_bound();
    let jobs = problem.jobs();
    let mut rng = Rng::new(params.seed);
    let mut scratch = Scratch::default();
    let mut recorder = Recorder::new();

    let mut order = problem.random_order(&mut rng);
    let start = problem.evaluate(&order, &mut scratch);
    recorder.offer(&order, start, clock(), 1, bound.total_lateness);
    let mut current = energy(start);

    let initial = 2.0 * problem.duration.iter().sum::<u64>() as f64 / jobs.max(1) as f64;
    let initial = initial.max(1.0);
    let cooling = FINAL_TEMPERATURE / initial;
    let mut temperature = initial;
    let mut evaluations = 1;
    while jobs > 1 && evaluations < params.max_evaluations && recorder.best() > bound {
        // The clock is comparatively slow to read.
        if evaluations % 64 == 1 {
            let mut progress = evaluations as f64 / params.max_evaluations as f64;
            if let Some(limit) = params.time_limit_ms {
                let elapsed = clock();
                if elapsed >= limit {
                    break;
                }
                progress = progress.max(elapsed as f64 / limit as f64);
            }
            temperature = initial * cooling.powf(progress);
        }
        evaluations += 1;
        let from = rng.below(jobs);
        let (low, high) = problem.window(&order, from);
        if low == high {
            continue;
        }
        let mut to = low + rng.below(high - low);
        if to >= from {
            to += 1;
        }
        move_job(&mut order, from, to);
        let objective = problem.evaluate(&order, &mut scratch);
        let worse = energy(objective) - current;
        if worse <= 0.0 || rng.unit() < (-worse / temperature).exp() {
            current += worse;
            if objective < recorder.best() {
                recorder.offer(
                    &order,
                    objective,
                    clock(),
                    evaluations,
                    bound.total_lateness,
                );
            }
        } else {
            move_job(&mut order, to, from);
        }
    }

    let proven_optimal = recorder.best() <= bound;
    recorder.finish(
        &problem,
        "evaluations",
        End {
            time_ms: clock(),
            work: evaluations,
            bound: bound.total_lateness,
            proven_optimal,
        },
    )
}
