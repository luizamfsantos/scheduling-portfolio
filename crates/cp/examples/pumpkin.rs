//! Runs Pumpkin on an instance file and prints a run:
//! `pumpkin <instance.json> [seed] [time-limit-ms]`.
//! Check it with the `solve verify` example of `scheduling-solvers`.

use std::process::ExitCode;
use std::time::Instant;

use scheduling_core::{Frame, Instance};
use scheduling_cp::pumpkin;
use scheduling_solvers::Params;
use serde::Serialize;

#[derive(Serialize)]
struct Run {
    mock: bool,
    instance: Instance,
    frames: Vec<Frame>,
}

fn run(args: &[String]) -> Result<String, String> {
    let [path, rest @ ..] = args else {
        return Err("usage: pumpkin <instance.json> [seed] [time-limit-ms]".into());
    };
    let number = |i: usize| {
        rest.get(i)
            .map(|text| text.parse::<u64>().map_err(|e| format!("{text}: {e}")))
            .transpose()
    };
    let params = Params {
        seed: number(0)?.unwrap_or(0),
        time_limit_ms: number(1)?,
        ..Params::default()
    };
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let instance: Instance = serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    let started = Instant::now();
    let clock = move || started.elapsed().as_millis() as u64;
    let frames = pumpkin(&instance, &params, &clock).map_err(|e| e.to_string())?;
    serde_json::to_string(&Run {
        mock: false,
        instance,
        frames,
    })
    .map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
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
