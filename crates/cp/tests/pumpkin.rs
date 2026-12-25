//! Cross-checks Pumpkin against brute force over all worker sequences.

use scheduling_core::{Frame, Instance, Job, Objective, Precedence, Solution, decode};
use scheduling_cp::pumpkin;
use scheduling_solvers::{MAX_FRAMES, Params};

/// Small linear congruential generator for test instances.
fn instance(seed: u64, jobs: usize, workers: usize) -> Instance {
    let mut state = seed;
    let mut next = move |n: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) % n
    };
    let job = (0..jobs)
        .map(|_| Job {
            duration: 1 + next(6) as u32,
            due: 1 + next(14) as u32,
        })
        .collect();
    let mut precedences = Vec::new();
    for after in 1..jobs {
        for before in 0..after {
            if next(100) < 20 {
                precedences.push(Precedence { before, after });
            }
        }
    }
    Instance {
        workers,
        jobs: job,
        precedences,
    }
}

/// The optimum over every way of ordering the jobs on the workers, decoded by
/// core. Shares nothing with the solvers' own search space.
fn brute_force(instance: &Instance) -> Objective {
    fn visit(instance: &Instance, sequences: &mut Vec<Vec<usize>>, best: &mut Option<Objective>) {
        let placed: usize = sequences.iter().map(Vec::len).sum();
        if placed == instance.jobs.len() {
            let solution = Solution {
                sequences: sequences.clone(),
            };
            if let Ok(schedule) = decode(instance, &solution)
                && best.is_none_or(|b| schedule.objective < b)
            {
                *best = Some(schedule.objective);
            }
            return;
        }
        // Insert the next job anywhere: this reaches every set of sequences.
        for worker in 0..sequences.len() {
            for position in 0..=sequences[worker].len() {
                sequences[worker].insert(position, placed);
                visit(instance, sequences, best);
                sequences[worker].remove(position);
            }
        }
    }
    let mut best = None;
    visit(instance, &mut vec![Vec::new(); instance.workers], &mut best);
    best.expect("an acyclic instance has a schedule")
}

fn check_frames(instance: &Instance, frames: &[Frame]) -> Objective {
    assert!((1..=MAX_FRAMES).contains(&frames.len()));
    let objectives: Vec<Objective> = frames
        .iter()
        .map(|frame| {
            let objective = decode(instance, &frame.solution).unwrap().objective;
            assert_eq!(
                (frame.objective, frame.makespan),
                (objective.total_lateness, objective.makespan)
            );
            assert!(frame.bound.unwrap() <= objective.total_lateness);
            objective
        })
        .collect();
    assert!(objectives.windows(2).all(|w| w[1] <= w[0]));
    *objectives.last().unwrap()
}

#[test]
fn matches_brute_force_and_proves_it() {
    for seed in 0..30 {
        let instance = instance(seed, 4 + seed as usize % 4, 1 + seed as usize % 3);
        let frames = pumpkin(&instance, &Params::default(), &|| 0).unwrap();
        let optimum = brute_force(&instance);
        assert_eq!(check_frames(&instance, &frames), optimum, "seed {seed}");
        let last = frames.last().unwrap();
        assert_eq!(last.counters["proven_optimal"], 1, "seed {seed}");
        assert_eq!(last.bound, Some(optimum.total_lateness), "seed {seed}");
    }
}

#[test]
fn is_reproducible_without_a_time_limit() {
    let instance = instance(2, 9, 2);
    let params = Params {
        seed: 3,
        ..Params::default()
    };
    let solve = || pumpkin(&instance, &params, &|| 0).unwrap();
    assert_eq!(solve(), solve());
}

#[test]
fn handles_degenerate_instances() {
    let empty = instance(0, 0, 2);
    let mut zero = instance(3, 5, 2);
    zero.jobs[0].duration = 0;
    zero.jobs[3].duration = 0;
    let mut crowd = instance(4, 3, 2);
    crowd.workers = 50;
    let mut relaxed = instance(5, 4, 2);
    relaxed.jobs[0].due = u32::MAX;
    for instance in [empty, zero, crowd, relaxed] {
        let frames = pumpkin(&instance, &Params::default(), &|| 0).unwrap();
        let found = check_frames(&instance, &frames);
        if instance.workers < 10 {
            assert_eq!(found, brute_force(&instance));
        }
    }
}

#[test]
fn rejects_cycles_and_oversized_instances() {
    let mut cyclic = instance(0, 2, 1);
    cyclic.precedences = vec![
        Precedence {
            before: 0,
            after: 1,
        },
        Precedence {
            before: 1,
            after: 0,
        },
    ];
    let mut huge = instance(1, 3, 1);
    huge.jobs[0].duration = u32::MAX;
    for instance in [cyclic, huge] {
        assert!(pumpkin(&instance, &Params::default(), &|| 0).is_err());
    }
}
