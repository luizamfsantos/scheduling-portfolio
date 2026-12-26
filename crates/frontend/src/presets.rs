//! Instances to start from.

use scheduling_core::{Instance, Job, Precedence};

/// The sizes offered as random instances.
pub const RANDOM_SIZES: [usize; 4] = [30, 60, 120, 240];

pub fn sample() -> Instance {
    serde_json::from_str(include_str!("../../../data/sample.json"))
        .expect("bundled sample is valid")
}

/// The benchmarks' base shape (3 workers, density 1, tightness 0.8), built as
/// `benchmarks/generate.py` does, with its own random numbers.
pub fn random(jobs: usize, seed: u64) -> Instance {
    const WORKERS: usize = 3;
    let mut state = seed;
    // SplitMix64.
    let mut below = move |n: u64| {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    };
    let duration: Vec<u64> = (0..jobs).map(|_| 1 + below(10)).collect();
    // Each ordered pair is an edge with probability 2 / (jobs - 1).
    let mut precedences = Vec::new();
    let mut finish = duration.clone();
    for after in 0..jobs {
        for before in 0..after {
            if below(jobs as u64 - 1) < 2 {
                precedences.push(Precedence { before, after });
                finish[after] = finish[after].max(finish[before] + duration[after]);
            }
        }
    }
    // (1 - tightness) times twice the work per worker.
    let spread = duration.iter().sum::<u64>() * 2 / (5 * WORKERS as u64);
    Instance {
        workers: WORKERS,
        jobs: duration
            .iter()
            .zip(finish)
            .map(|(&duration, finish)| Job {
                duration: duration as u32,
                due: (finish + below(spread.max(1))) as u32,
            })
            .collect(),
        precedences,
    }
}

#[cfg(test)]
mod tests {
    use scheduling_core::validate_instance;

    use super::*;
    use crate::checks::Limits;

    #[test]
    fn random_instances_are_valid_and_the_server_takes_the_small_ones() {
        let limits = Limits::bundled();
        for seed in 0..50 {
            for jobs in RANDOM_SIZES {
                let instance = random(jobs, seed);
                validate_instance(&instance).unwrap();
                assert!(instance.precedences.len() <= limits.browser_max_precedences);
                assert_eq!(
                    limits.server_refusal(&instance).is_none(),
                    jobs <= limits.max_jobs,
                    "{jobs} jobs, seed {seed}: {:?}",
                    limits.server_refusal(&instance)
                );
            }
        }
    }
}
