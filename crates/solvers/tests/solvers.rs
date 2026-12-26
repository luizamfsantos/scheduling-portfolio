//! Cross-checks the solvers against brute force over all worker sequences.

use scheduling_core::{Frame, Instance, Job, Objective, Precedence, Solution, decode};
use scheduling_solvers::{Error, MAX_FRAMES, Params, annealing, grasp};

type Solver = fn(&Instance, &Params, scheduling_solvers::Clock) -> Result<Vec<Frame>, Error>;

const SOLVERS: &[(&str, Solver)] = &[
    ("annealing", annealing),
    ("grasp", grasp),
    #[cfg(feature = "highs")]
    ("highs", scheduling_solvers::highs),
];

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
fn solvers_match_brute_force() {
    let params = Params {
        max_evaluations: 20_000,
        ..Params::default()
    };
    for seed in 0..30 {
        let instance = instance(seed, 4 + seed as usize % 4, 1 + seed as usize % 3);
        let optimum = brute_force(&instance);
        for &(name, solve) in SOLVERS {
            let frames = solve(&instance, &params, &|| 0).unwrap();
            let found = check_frames(&instance, &frames);
            assert_eq!(found, optimum, "{name}, seed {seed}");
            let bound = frames.last().unwrap().bound.unwrap();
            assert!(bound <= optimum.total_lateness, "{name}, seed {seed}");
        }
    }
}

#[test]
fn heuristics_are_reproducible_and_keep_few_frames() {
    let instance = instance(1, 40, 3);
    let params = Params {
        seed: 5,
        max_evaluations: 5_000,
        ..Params::default()
    };
    for solve in [annealing, grasp] {
        let frames = solve(&instance, &params, &|| 0).unwrap();
        check_frames(&instance, &frames);
        assert_eq!(frames, solve(&instance, &params, &|| 0).unwrap());
        // The first frame is the first incumbent, the last one the best.
        assert_eq!(frames[0].counters["evaluations"], 1);
        assert!(frames.last().unwrap().counters.contains_key("best_ms"));
    }
}

#[test]
fn handles_degenerate_instances() {
    let empty = instance(0, 0, 2);
    let mut zero = instance(3, 5, 2);
    zero.jobs[0].duration = 0;
    zero.jobs[3].duration = 0;
    let mut crowd = instance(4, 3, 2);
    crowd.workers = 50;
    for instance in [empty, zero, crowd] {
        for &(name, solve) in SOLVERS {
            let frames = solve(&instance, &Params::default(), &|| 0).unwrap();
            let found = check_frames(&instance, &frames);
            if instance.workers < 10 {
                assert_eq!(found, brute_force(&instance), "{name}");
            }
        }
    }
}

#[test]
fn keeps_the_first_incumbent_and_its_time() {
    // One job: the first schedule is the only one.
    let instance = instance(0, 1, 1);
    for &(name, solve) in SOLVERS {
        let time = std::cell::Cell::new(0);
        let clock = || {
            time.set(time.get() + 1);
            time.get()
        };
        let frames = solve(&instance, &Params::default(), &clock).unwrap();
        assert_eq!(frames.len(), 2, "{name}");
        assert_eq!(frames[0].time_ms, frames[1].counters["best_ms"], "{name}");
        assert!(frames[0].time_ms < frames[1].time_ms, "{name}");
    }
}

#[test]
fn rejects_cyclic_precedences() {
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
    for &(_, solve) in SOLVERS {
        assert!(solve(&cyclic, &Params::default(), &|| 0).is_err());
    }
}
