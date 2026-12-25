//! Runs received from elsewhere: the API and precomputed files.

use scheduling_core::{Frame, Instance, decode};
use serde::{Deserialize, Serialize};

/// Response of the solve endpoint.
#[derive(Debug, Serialize, Deserialize)]
pub struct Solved {
    pub frames: Vec<Frame>,
}

/// A saved run of one solver on one instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Precomputed {
    /// True for placeholder data that did not come from the named solver.
    #[serde(default)]
    pub mock: bool,
    pub instance: Instance,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_precomputed_runs_are_valid() {
        for json in [
            include_str!("../assets/mock/precomputed/cp-sat.json"),
            include_str!("../assets/mock/precomputed/gurobi.json"),
        ] {
            let run: Precomputed = serde_json::from_str(json).unwrap();
            assert!(run.mock);
            verify(&run.instance, &run.frames).unwrap();
        }
    }
}
