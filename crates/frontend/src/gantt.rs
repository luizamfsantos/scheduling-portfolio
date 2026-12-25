//! Geometry of the Gantt chart, in time units and worker rows.

use scheduling_core::{Instance, Schedule};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub start: f64,
    pub length: f64,
    pub row: f64,
}

/// Time a worker sits idle before a job, waiting for a predecessor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wait {
    pub worker: usize,
    pub start: u64,
    pub end: u64,
}

/// Blocks indexed by job id.
pub fn blocks(schedule: &Schedule) -> Vec<Block> {
    schedule
        .jobs
        .iter()
        .map(|j| Block {
            start: j.start as f64,
            length: (j.end - j.start) as f64,
            row: j.worker as f64,
        })
        .collect()
}

pub fn waits(instance: &Instance, schedule: &Schedule) -> Vec<Wait> {
    let mut waits = Vec::new();
    for worker in 0..instance.workers {
        let mut jobs: Vec<_> = schedule
            .jobs
            .iter()
            .filter(|j| j.worker == worker)
            .collect();
        jobs.sort_by_key(|j| j.start);
        let mut free = 0;
        for job in jobs {
            if job.start > free {
                waits.push(Wait {
                    worker,
                    start: free,
                    end: job.start,
                });
            }
            free = job.end;
        }
    }
    waits
}

/// Blocks part of the way from `from` to `to`; `t` runs from 0 to 1.
pub fn interpolate(from: &[Block], to: &[Block], t: f64) -> Vec<Block> {
    // Ease in and out.
    let t = t.clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let mix = |a: f64, b: f64| a + (b - a) * t;
    to.iter()
        .enumerate()
        .map(|(i, &to)| match from.get(i) {
            Some(from) => Block {
                start: mix(from.start, to.start),
                length: mix(from.length, to.length),
                row: mix(from.row, to.row),
            },
            None => to,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use scheduling_core::{Solution, decode};

    use super::*;

    #[test]
    fn finds_waiting_time() {
        let instance: Instance = serde_json::from_str(
            r#"{"workers":2,"jobs":[{"duration":3,"due":9},{"duration":2,"due":9}],
                "precedences":[{"before":0,"after":1}]}"#,
        )
        .unwrap();
        let schedule = decode(
            &instance,
            &Solution {
                sequences: vec![vec![0], vec![1]],
            },
        )
        .unwrap();
        assert_eq!(
            waits(&instance, &schedule),
            [Wait {
                worker: 1,
                start: 0,
                end: 3
            }]
        );
    }

    #[test]
    fn interpolation_reaches_both_ends() {
        let a = [Block {
            start: 0.0,
            length: 2.0,
            row: 0.0,
        }];
        let b = [Block {
            start: 4.0,
            length: 2.0,
            row: 1.0,
        }];
        assert_eq!(interpolate(&a, &b, 0.0), a);
        assert_eq!(interpolate(&a, &b, 1.0), b);
        assert_eq!(interpolate(&a, &b, 0.5)[0].start, 2.0);
    }
}
