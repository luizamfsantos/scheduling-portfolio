# scheduling-portfolio

A public portfolio that animates solvers improving a schedule.

## Problem

Assign jobs to workers and order the jobs on each worker.

- Each job has an integer **duration** and **due time**.
- **Precedence** `a → b`: `b` cannot start until `a` has finished, on any worker.
- Workers are identical, run one job at a time, without preemption. All jobs and
  workers are available from time 0.
- Objective, lexicographic: minimize **total lateness**
  `Σ max(0, completion - due)`, then **makespan**.

## Architecture

| Path              | Package               | Role                                           |
|-------------------|-----------------------|------------------------------------------------|
| `crates/core`     | `scheduling-core`     | Instance, solution, frame, validator, decoder  |
| `crates/solvers`  | `scheduling-solvers`  | Annealing and GRASP (run in the browser), HiGHS |
| `crates/cp`       | `scheduling-cp`       | Pumpkin CP solver (runs in the browser)        |
| `crates/api`      | `scheduling-api`      | Rust API on GCP Cloud Run; HiGHS               |
| `crates/frontend` | `scheduling-frontend` | Leptos/WASM app on GitHub Pages                |
| `benchmarks/`     |                       | Benchmark definitions and results              |
| `data/`           |                       | Instances (JSON)                               |
| `infra/terraform` |                       | GCP infrastructure                             |

Package names are prefixed because a crate named `core` would shadow Rust's
built-in `core`.

## Shared model (`scheduling-core`)

- `Instance { workers, jobs: [{ duration, due }], precedences: [{ before, after }] }`.
  A job's id is its index in `jobs`.
- `Solution { sequences }`: one ordered list of job ids per worker.
- `decode` turns a solution into a semi-active schedule (every job starts as early
  as its predecessor and its worker allow). It rejects **deadlocks**: worker
  orders that, combined with precedence, form a cycle.
- `Frame { time_ms, objective, makespan, bound?, solution, counters }`: one step of
  the animation. `objective` is total lateness, `bound` is a lower bound on it,
  and `time_ms` is the time since the solve started.

Every solver, in the browser or in the API, reports progress as `Frame`s, and every
solution goes through the same decoder, so results are comparable.

## Rules

- `scheduling-core` and `scheduling-solvers` must build for
  `wasm32-unknown-unknown`: no threads, filesystem, system clock or native
  dependencies. Callers supply `time_ms` and random seeds. The `highs` feature
  is native only.
- `scheduling-cp` must also build for wasm32. Unlike those two, it reads the
  clock for Pumpkin's time limit, through `wasm-bindgen` in the browser.
- Never commit secrets, solver license files, `.env`, Terraform state or `*.tfvars`.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p scheduling-core -p scheduling-solvers -p scheduling-cp --target wasm32-unknown-unknown
```
