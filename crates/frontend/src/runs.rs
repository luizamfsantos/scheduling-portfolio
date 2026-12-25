//! Runs received from elsewhere: the API.

use scheduling_core::{Frame, Instance, decode};
use serde::{Deserialize, Serialize};

/// Response of the solve endpoint.
#[derive(Debug, Serialize, Deserialize)]
pub struct Solved {
    pub frames: Vec<Frame>,
}

/// Checks that every frame decodes to the objective it claims.
pub fn verify(instance: &Instance, frames: &[Frame]) -> Result<(), String> {
    if frames.is_empty() {
        return Err("the run has no frames".into());
    }
    for (i, frame) in frames.iter().enumerate() {
        let objective = decode(instance, &frame.solution)
            .map_err(|e| format!("frame {i}: {e}"))?
            .objective;
        if (frame.objective, frame.makespan) != (objective.total_lateness, objective.makespan) {
            return Err(format!("frame {i} reports the wrong objective"));
        }
    }
    Ok(())
}
