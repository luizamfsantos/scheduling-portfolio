//! Frontend logic that does not touch the DOM, so it can be tested natively.
//! The UI is in the `scheduling-frontend` binary, the Web Worker in `worker`.

pub mod checks;
pub mod gantt;
pub mod presets;
pub mod protocol;
pub mod runs;
