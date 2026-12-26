//! Runs a solver on an instance file, or checks a saved run.
//!
//! ```sh
//! solve <annealing|grasp|highs> <instance.json> [seed] [time-limit-ms]
//! solve verify <run.json>
//! ```
//!
//! Both print `{ "mock": false, "instance": .., "frames": [..] }`, the format of
//! saved runs, after decoding every frame with `scheduling-core`.

use std::process::ExitCode;
use std::time::Instant;

use scheduling_core::{Frame, Instance, decode};
use scheduling_solvers::{MAX_FRAMES, Params, annealing, grasp};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Run {
    mock: bool,
    instance: Instance,
    frames: Vec<Frame>,
}

/// Every frame must decode to what it claims, never get worse and respect its bound.
fn verify(run: &Run) -> Result<(), String> {
    if run.frames.len() > MAX_FRAMES {
        return Err(format!("{} frames", run.frames.len()));
    }
    let mut previous = None;
    for (i, frame) in run.frames.iter().enumerate() {
        let objective = decode(&run.instance, &frame.solution)
            .map_err(|e| format!("frame {i}: {e}"))?
            .objective;
        if (frame.objective, frame.makespan) != (objective.total_lateness, objective.makespan) {
            return Err(format!("frame {i} reports the wrong objective"));
        }
        if frame.bound.is_some_and(|bound| bound > frame.objective) {
            return Err(format!("frame {i} has a bound above its objective"));
        }
        if previous.is_some_and(|p| objective > p) {
            return Err(format!("frame {i} is worse than the one before"));
        }
        previous = Some(objective);
    }
    Ok(())
}

fn read<T: for<'de> Deserialize<'de>>(path: &str) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))
}

fn run(args: &[String]) -> Result<Run, String> {
    let usage = "usage: solve <annealing|grasp|highs|verify> <file> [seed] [time-limit-ms]";
    let [solver, path, rest @ ..] = args else {
        return Err(usage.into());
    };
    if solver == "verify" {
        return read(path);
    }
    let number = |i: usize| {
        rest.get(i)
            .map(|text| text.parse::<u64>().map_err(|e| format!("{text}: {e}")))
            .transpose()
    };
    let mut params = Params {
        seed: number(0)?.unwrap_or(0),
        time_limit_ms: number(1)?,
        ..Params::default()
    };
    if params.time_limit_ms.is_some() {
        params.max_evaluations = u64::MAX;
    }
    let instance: Instance = read(path)?;
    let started = Instant::now();
    let clock = move || started.elapsed().as_millis() as u64;
    let frames = match solver.as_str() {
        "annealing" => annealing(&instance, &params, &clock),
        "grasp" => grasp(&instance, &params, &clock),
        #[cfg(feature = "highs")]
        "highs" => scheduling_solvers::highs(&instance, &params, &clock),
        _ => return Err(usage.into()),
    }
    .map_err(|e| e.to_string())?;
    Ok(Run {
        mock: false,
        instance,
        frames,
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = run(&args).and_then(|run| {
        verify(&run)?;
        serde_json::to_string(&run).map_err(|e| e.to_string())
    });
    match result {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
