//! Instant input checks and the difficulty label.

use std::sync::LazyLock;

use scheduling_core::{Instance, Job, Precedence, find_cycle};
use serde::Deserialize;

const LIMITS_JSON: &str = include_str!("../../../data/limits.json");

/// From `data/limits.json`. The `max_*` fields are the server's, which the API
/// enforces; the `browser_*` fields bound what can be entered at all.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Limits {
    pub max_workers: u32,
    pub max_jobs: usize,
    pub max_precedences: usize,
    pub max_duration: u32,
    pub max_due: u32,
    pub browser_max_jobs: usize,
    pub browser_max_precedences: usize,
    pub browser_max_due: u32,
}

impl Limits {
    pub fn bundled() -> Self {
        serde_json::from_str(LIMITS_JSON).expect("bundled limits are valid")
    }

    /// Why the server would refuse `instance`, if it would.
    pub fn server_refusal(&self, instance: &Instance) -> Option<String> {
        let longest = instance.jobs.iter().map(|j| j.duration).max();
        let latest = instance.jobs.iter().map(|j| j.due).max();
        [
            ("jobs", instance.jobs.len(), self.max_jobs),
            ("workers", instance.workers, self.max_workers as usize),
            (
                "precedences",
                instance.precedences.len(),
                self.max_precedences,
            ),
            (
                "time units per job",
                longest.unwrap_or(0) as usize,
                self.max_duration as usize,
            ),
            (
                "as the latest due time",
                latest.unwrap_or(0) as usize,
                self.max_due as usize,
            ),
        ]
        .into_iter()
        .find(|&(_, value, max)| value > max)
        .map(|(what, value, max)| {
            format!("The HiGHS server accepts at most {max} {what}; this instance has {value}.")
        })
    }
}

/// What the user has typed. Precedences hold positions in `jobs`.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub workers: String,
    /// `(duration, due)` per job.
    pub jobs: Vec<(String, String)>,
    pub precedences: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
    Intractable,
}

impl Difficulty {
    pub fn label(self) -> &'static str {
        match self {
            Self::Easy => "Easy",
            Self::Medium => "Medium",
            Self::Hard => "Hard",
            Self::Intractable => "Intractable",
        }
    }
}

/// An instance shape the benchmarks measured.
#[derive(Debug, Clone, Copy, Deserialize)]
struct Shape {
    jobs: usize,
    workers: f64,
    density: f64,
    tightness: f64,
}

/// The measured shapes by tier, written by `benchmarks/analyze.py`.
#[derive(Deserialize)]
struct Tiers {
    easy: Vec<Shape>,
    medium: Vec<Shape>,
    hard: Vec<Shape>,
    blocked: Vec<Shape>,
}

static TIERS: LazyLock<Tiers> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        tiers: Tiers,
    }
    serde_json::from_str::<File>(LIMITS_JSON)
        .expect("bundled tiers are valid")
        .tiers
});

/// The tier of the measured shape nearest to `instance`, among those of the
/// smallest measured size that is at least as large. `finish` is each job's
/// earliest finish. Density and tightness are as in `benchmarks/generate.py`.
fn difficulty(jobs: &[Job], workers: u32, edges: usize, finish: &[u64]) -> Difficulty {
    let n = jobs.len();
    let work: u64 = jobs.iter().map(|j| u64::from(j.duration)).sum();
    let slack: u64 = jobs
        .iter()
        .zip(finish)
        .map(|(job, &end)| u64::from(job.due).saturating_sub(end))
        .sum();
    let workers = f64::from(workers);
    let density = edges as f64 / n as f64;
    let tightness = (1.0 - (slack as f64 / n as f64) / (work as f64 / workers)).max(0.0);
    let distance = |s: &Shape| {
        (s.workers - workers).abs() / 3.0
            + (s.density - density).abs() / 2.0
            + (s.tightness - tightness).abs() / 0.3
    };
    let shapes = || {
        [
            (Difficulty::Easy, &TIERS.easy),
            (Difficulty::Medium, &TIERS.medium),
            (Difficulty::Hard, &TIERS.hard),
            (Difficulty::Intractable, &TIERS.blocked),
        ]
        .into_iter()
        .flat_map(|(tier, shapes)| shapes.iter().map(move |s| (tier, s)))
    };
    let size = shapes().map(|(_, s)| s.jobs).filter(|&s| s >= n).min();
    shapes()
        .filter(|(_, s)| size.is_none_or(|size| s.jobs == size))
        .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
        .map_or(Difficulty::Intractable, |(tier, _)| tier)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Present only when there are no errors.
    pub instance: Option<Instance>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub difficulty: Option<Difficulty>,
}

/// Jobs are numbered from 1 on screen.
pub fn job_name(job: usize) -> String {
    format!("J{}", job + 1)
}

fn number(text: &str, what: &str, max: u32, errors: &mut Vec<String>) -> u32 {
    match text.trim().parse::<u32>() {
        Ok(value) if (1..=max).contains(&value) => value,
        _ => {
            errors.push(format!("{what} must be a whole number from 1 to {max}."));
            0
        }
    }
}

pub fn check(draft: &Draft, limits: &Limits) -> Report {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    let workers = number(&draft.workers, "Workers", limits.max_workers, &mut errors);
    if draft.jobs.is_empty() {
        errors.push("Add at least one job.".into());
    }
    if draft.jobs.len() > limits.browser_max_jobs {
        errors.push(format!("At most {} jobs.", limits.browser_max_jobs));
    }
    if draft.precedences.len() > limits.browser_max_precedences {
        errors.push(format!(
            "At most {} precedences.",
            limits.browser_max_precedences
        ));
    }
    let jobs: Vec<Job> = draft
        .jobs
        .iter()
        .enumerate()
        .map(|(i, (duration, due))| {
            let name = job_name(i);
            Job {
                duration: number(
                    duration,
                    &format!("{name} duration"),
                    limits.max_duration,
                    &mut errors,
                ),
                due: number(
                    due,
                    &format!("{name} due time"),
                    limits.browser_max_due,
                    &mut errors,
                ),
            }
        })
        .collect();

    let mut edges = Vec::new();
    for &(before, after) in &draft.precedences {
        if before >= jobs.len() || after >= jobs.len() {
            errors.push("A precedence refers to a missing job.".into());
        } else if before == after {
            errors.push(format!("{} cannot precede itself.", job_name(before)));
        } else if edges.contains(&(before, after)) {
            warnings.push(format!(
                "{} → {} is listed twice.",
                job_name(before),
                job_name(after)
            ));
        } else {
            edges.push((before, after));
        }
    }
    let cycle = find_cycle(jobs.len(), &edges);
    if let Some(cycle) = &cycle {
        let mut names: Vec<String> = cycle.iter().map(|&j| job_name(j)).collect();
        names.push(names[0].clone());
        errors.push(format!("Precedences form a cycle: {}.", names.join(" → ")));
    }

    if !errors.is_empty() {
        return Report {
            instance: None,
            errors,
            warnings,
            difficulty: None,
        };
    }

    // Earliest possible finish of each job, ignoring the number of workers.
    // Relaxing `jobs.len()` times reaches the longest path in an acyclic graph.
    let mut finish: Vec<u64> = jobs.iter().map(|j| u64::from(j.duration)).collect();
    for _ in 0..jobs.len() {
        for &(before, after) in &edges {
            finish[after] = finish[after].max(finish[before] + u64::from(jobs[after].duration));
        }
    }
    for (i, job) in jobs.iter().enumerate() {
        if finish[i] > u64::from(job.due) {
            warnings.push(format!(
                "{}: earliest finish {} > due {}",
                job_name(i),
                finish[i],
                job.due
            ));
        }
    }

    let difficulty = difficulty(&jobs, workers, edges.len(), &finish);

    Report {
        instance: Some(Instance {
            workers: workers as usize,
            jobs,
            precedences: edges
                .into_iter()
                .map(|(before, after)| Precedence { before, after })
                .collect(),
        }),
        errors,
        warnings,
        difficulty: Some(difficulty),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(workers: &str, jobs: &[(&str, &str)], precedences: &[(usize, usize)]) -> Draft {
        Draft {
            workers: workers.into(),
            jobs: jobs.iter().map(|&(a, b)| (a.into(), b.into())).collect(),
            precedences: precedences.to_vec(),
        }
    }

    #[test]
    fn accepts_a_valid_draft() {
        let report = check(
            &draft("2", &[("2", "5"), ("3", "9")], &[(0, 1)]),
            &Limits::bundled(),
        );
        assert!(report.errors.is_empty() && report.warnings.is_empty());
        assert_eq!(report.instance.unwrap().precedences.len(), 1);
        assert_eq!(report.difficulty, Some(Difficulty::Easy));
    }

    #[test]
    fn reports_bad_numbers_and_cycles() {
        let report = check(
            &draft("0", &[("x", "5"), ("3", "9")], &[(0, 1), (1, 0)]),
            &Limits::bundled(),
        );
        assert!(report.instance.is_none());
        assert_eq!(report.errors.len(), 3, "{:?}", report.errors);
        assert!(report.errors[2].contains("cycle"));
    }

    #[test]
    fn warns_about_unavoidable_lateness() {
        let report = check(
            &draft("2", &[("4", "4"), ("4", "6")], &[(0, 1)]),
            &Limits::bundled(),
        );
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(report.warnings[0], "J2: earliest finish 8 > due 6");
    }

    #[test]
    fn labels_benchmark_instances_with_their_measured_tier() {
        #[derive(Deserialize)]
        struct Row {
            name: String,
            #[serde(flatten)]
            instance: Instance,
        }
        for line in include_str!("../../../benchmarks/instances.jsonl").lines() {
            let Row { name, instance } = serde_json::from_str(line).unwrap();
            let draft = Draft {
                workers: instance.workers.to_string(),
                jobs: instance
                    .jobs
                    .iter()
                    .map(|j| (j.duration.to_string(), j.due.to_string()))
                    .collect(),
                precedences: instance
                    .precedences
                    .iter()
                    .map(|p| (p.before, p.after))
                    .collect(),
            };
            let found = check(&draft, &Limits::bundled()).difficulty.unwrap();
            // The name is `n<jobs>-m<workers>-d<density>-t<tightness>-s<seed>`.
            let shape: Vec<f64> = name
                .split('-')
                .map(|part| part[1..].parse().unwrap())
                .collect();
            let is_cell = |s: &&Shape| {
                (s.jobs as f64, s.workers, s.density, s.tightness)
                    == (shape[0], shape[1], shape[2], shape[3])
            };
            let measured = if TIERS.easy.iter().any(|s| is_cell(&s)) {
                Difficulty::Easy
            } else if TIERS.medium.iter().any(|s| is_cell(&s)) {
                Difficulty::Medium
            } else if TIERS.hard.iter().any(|s| is_cell(&s)) {
                Difficulty::Hard
            } else {
                Difficulty::Intractable
            };
            assert_eq!(found, measured, "{name}");
        }
    }
}
