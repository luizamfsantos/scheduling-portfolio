//! Instant input checks and the difficulty label.

use scheduling_core::{Instance, Job, Precedence, find_cycle};
use serde::Deserialize;

/// Placeholder limits. To be replaced by `data/limits.json` once it exists.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Limits {
    pub max_workers: u32,
    pub max_jobs: usize,
    pub max_precedences: usize,
    pub max_duration: u32,
    pub max_due: u32,
    pub easy_max_jobs: usize,
    pub medium_max_jobs: usize,
}

impl Limits {
    pub fn mock() -> Self {
        serde_json::from_str(include_str!("../assets/mock/limits.json"))
            .expect("bundled limits are valid")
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
}

impl Difficulty {
    pub fn label(self) -> &'static str {
        match self {
            Self::Easy => "Easy",
            Self::Medium => "Medium",
            Self::Hard => "Hard",
        }
    }

    fn harder(self) -> Self {
        match self {
            Self::Easy => Self::Medium,
            _ => Self::Hard,
        }
    }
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
    if draft.jobs.len() > limits.max_jobs {
        errors.push(format!("At most {} jobs.", limits.max_jobs));
    }
    if draft.precedences.len() > limits.max_precedences {
        errors.push(format!("At most {} precedences.", limits.max_precedences));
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
                    limits.max_due,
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
                "{} is late in every schedule: it cannot finish before {}, due {}.",
                job_name(i),
                finish[i],
                job.due
            ));
        }
    }

    let mut difficulty = if jobs.len() <= limits.easy_max_jobs {
        Difficulty::Easy
    } else if jobs.len() <= limits.medium_max_jobs {
        Difficulty::Medium
    } else {
        Difficulty::Hard
    };
    // Tight due times: an even split of the work ends after the average due time.
    let work: u64 = jobs.iter().map(|j| u64::from(j.duration)).sum();
    let due: u64 = jobs.iter().map(|j| u64::from(j.due)).sum();
    if work * jobs.len() as u64 > due * u64::from(workers) {
        difficulty = difficulty.harder();
    }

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
            &Limits::mock(),
        );
        assert!(report.errors.is_empty() && report.warnings.is_empty());
        assert_eq!(report.instance.unwrap().precedences.len(), 1);
        assert_eq!(report.difficulty, Some(Difficulty::Easy));
    }

    #[test]
    fn reports_bad_numbers_and_cycles() {
        let report = check(
            &draft("0", &[("x", "5"), ("3", "9")], &[(0, 1), (1, 0)]),
            &Limits::mock(),
        );
        assert!(report.instance.is_none());
        assert_eq!(report.errors.len(), 3, "{:?}", report.errors);
        assert!(report.errors[2].contains("cycle"));
    }

    #[test]
    fn warns_about_unavoidable_lateness() {
        let report = check(
            &draft("2", &[("4", "4"), ("4", "6")], &[(0, 1)]),
            &Limits::mock(),
        );
        assert_eq!(report.warnings.len(), 1);
        assert!(report.warnings[0].starts_with("J2"));
    }
}
