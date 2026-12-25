//! JSON messages between the page and the Web Worker.

use scheduling_core::{Frame, Instance};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocalSolver {
    Annealing,
    Grasp,
    Pumpkin,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub solver: LocalSolver,
    pub instance: Instance,
    pub seed: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    /// The worker has loaded and accepts a [`Request`].
    Ready,
    Frame(Frame),
    Done,
    Error(String),
}
