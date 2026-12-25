use std::collections::BTreeMap;

use scheduling_core::*;

fn sample() -> Instance {
    serde_json::from_str(include_str!("../../../data/sample.json")).unwrap()
}

fn solution(sequences: &[&[JobId]]) -> Solution {
    Solution {
        sequences: sequences.iter().map(|s| s.to_vec()).collect(),
    }
}

fn instance(workers: usize, jobs: usize, precedences: &[(JobId, JobId)]) -> Instance {
    Instance {
        workers,
        jobs: vec![
            Job {
                duration: 2,
                due: 3
            };
            jobs
        ],
        precedences: precedences
            .iter()
            .map(|&(before, after)| Precedence { before, after })
            .collect(),
    }
}

#[test]
fn decodes_the_sample() {
    let schedule = decode(&sample(), &solution(&[&[0, 3, 5], &[1, 4, 7], &[2, 6]])).unwrap();
    let times: Vec<_> = schedule.jobs.iter().map(|j| (j.start, j.end)).collect();
    assert_eq!(
        times,
        [
            (0, 4),
            (0, 3),
            (0, 2),
            (4, 9),
            (3, 6),
            (9, 13),
            (2, 4),
            (6, 9)
        ]
    );
    // Only job 5 is late: it ends at 13 and is due at 12.
    assert_eq!(
        schedule.objective,
        Objective {
            total_lateness: 1,
            makespan: 13
        }
    );
}

#[test]
fn waits_for_a_predecessor_on_another_worker() {
    let schedule = decode(&instance(2, 2, &[(0, 1)]), &solution(&[&[0], &[1]])).unwrap();
    assert_eq!((schedule.jobs[1].worker, schedule.jobs[1].start), (1, 2));
}

#[test]
fn rejects_deadlock_on_one_worker() {
    let result = decode(&instance(1, 2, &[(0, 1)]), &solution(&[&[1, 0]]));
    assert!(matches!(result, Err(Error::Deadlock(c)) if c.len() == 2));
}

#[test]
fn rejects_deadlock_across_workers() {
    // 0 -> 3 and 2 -> 1, but each worker runs the dependent job first.
    let result = decode(
        &instance(2, 4, &[(0, 3), (2, 1)]),
        &solution(&[&[1, 0], &[3, 2]]),
    );
    assert!(matches!(result, Err(Error::Deadlock(c)) if c.len() == 4));
}

#[test]
fn finds_cycles_in_edge_order() {
    assert_eq!(find_cycle(3, &[(0, 1), (1, 2), (0, 2)]), None);
    assert_eq!(find_cycle(2, &[(1, 1)]), Some(vec![1]));
    let edges = [(0, 1), (1, 2), (2, 3), (3, 1), (2, 0)];
    let cycle = find_cycle(4, &edges).unwrap();
    for (i, &from) in cycle.iter().enumerate() {
        assert!(edges.contains(&(from, cycle[(i + 1) % cycle.len()])));
    }
}

#[test]
fn rejects_invalid_instances() {
    assert_eq!(
        validate_instance(&instance(0, 1, &[])),
        Err(Error::NoWorkers)
    );
    assert_eq!(
        validate_instance(&instance(1, 1, &[(0, 1)])),
        Err(Error::UnknownJob(1))
    );
    assert!(matches!(
        validate_instance(&instance(1, 2, &[(0, 1), (1, 0)])),
        Err(Error::PrecedenceCycle(_))
    ));
}

#[test]
fn rejects_invalid_solutions() {
    let instance = instance(2, 2, &[]);
    let check = |s: &[&[JobId]]| validate_solution(&instance, &solution(s));
    assert_eq!(
        check(&[&[0, 1]]),
        Err(Error::WorkerCount {
            expected: 2,
            found: 1
        })
    );
    assert_eq!(check(&[&[0, 2], &[1]]), Err(Error::UnknownJob(2)));
    assert_eq!(check(&[&[0], &[0, 1]]), Err(Error::DuplicateJob(0)));
    assert_eq!(check(&[&[0], &[]]), Err(Error::MissingJob(1)));
    assert_eq!(check(&[&[1, 0], &[]]), Ok(()));
}

#[test]
fn orders_objectives_by_lateness_then_makespan() {
    let objective = |total_lateness, makespan| Objective {
        total_lateness,
        makespan,
    };
    assert!(objective(1, 100) < objective(2, 1));
    assert!(objective(1, 5) < objective(1, 6));
}

#[test]
fn frame_round_trips_through_json() {
    let frame = Frame::new(
        &sample(),
        solution(&[&[0, 3, 5], &[1, 4, 7], &[2, 6]]),
        42,
        None,
        BTreeMap::from([("iterations".to_string(), 7)]),
    )
    .unwrap();
    assert_eq!((frame.objective, frame.makespan), (1, 13));
    let json = serde_json::to_string(&frame).unwrap();
    assert!(!json.contains("bound"));
    assert_eq!(serde_json::from_str::<Frame>(&json).unwrap(), frame);
}
