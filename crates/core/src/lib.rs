//! Shared scheduling model: instances, solutions, frames, validation and decoding.

mod decode;
mod model;
mod validate;

pub use decode::{Schedule, ScheduledJob, decode};
pub use model::{
    Frame, Instance, Job, JobId, Objective, Precedence, Solution, SolveStatus, Solved,
};
pub use validate::{Error, find_cycle, validate_instance, validate_solution};
