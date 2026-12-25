//! Exact solver: a time-indexed MILP solved by HiGHS on one thread.
//!
//! `y[j][t]` is 1 if job `j` has started by time `t`. Workers are identical, so
//! the model only limits how many jobs run at once; workers are assigned
//! afterwards. The objective is `lateness * (horizon + 1) + makespan`, which
//! orders solutions lexicographically.

use std::ffi::{CStr, c_char, c_int, c_void};

use highs::{Col, HighsModelStatus, HighsSolutionStatus, RowProblem, Sense};
use scheduling_core::{Frame, Instance, JobId};

use crate::frames::{End, Recorder};
use crate::problem::{Problem, Scratch};
use crate::{Clock, Error, Params};

struct Model<'a> {
    problem: Problem<'a>,
    horizon: u64,
    /// Column of `y[j][t]` for `t` from the earliest to the latest start of `j`.
    y: Vec<Vec<usize>>,
}

impl Model<'_> {
    /// The order of the jobs by start time in a solution of the MILP.
    fn order(&self, values: &[f64]) -> Vec<JobId> {
        let p = &self.problem;
        let start: Vec<u64> = (0..p.jobs())
            .map(|j| p.head[j] + self.y[j].iter().filter(|&&c| values[c] < 0.5).count() as u64)
            .collect();
        p.order_by_start(&start)
    }

    /// Converts a bound on the MILP objective into one on total lateness.
    fn lateness_bound(&self, dual: f64) -> u64 {
        let weight = (self.horizon + 1) as f64;
        let bound = ((dual - self.horizon as f64) / weight - 1e-6).ceil();
        let trivial = self.problem.lower_bound().total_lateness;
        if bound.is_finite() && bound > 0.0 {
            trivial.max(bound as u64)
        } else {
            trivial
        }
    }
}

struct Context<'a> {
    model: Model<'a>,
    recorder: Recorder,
    scratch: Scratch,
    clock: Clock<'a>,
}

unsafe extern "C" fn on_improvement(
    kind: c_int,
    _message: *const c_char,
    data: *const highs_sys::HighsCallbackDataOut,
    _input: *mut highs_sys::HighsCallbackDataIn,
    context: *mut c_void,
) {
    if kind != highs_sys::kHighsCallbackMipImprovingSolution as c_int {
        return;
    }
    // SAFETY: `context` is the `Context` passed to `Highs_setCallback`, used by
    // nothing else while HiGHS runs, and `data` is valid during the call.
    let (context, data) = unsafe { (&mut *context.cast::<Context>(), &*data) };
    if data.mip_solution.is_null() {
        return;
    }
    // SAFETY: HiGHS provides one value per column.
    let values =
        unsafe { std::slice::from_raw_parts(data.mip_solution, data.mip_solution_size as usize) };
    let order = context.model.order(values);
    let objective = context.model.problem.evaluate(&order, &mut context.scratch);
    context.recorder.offer(
        &order,
        objective,
        (context.clock)(),
        data.mip_node_count.max(0) as u64,
        context.model.lateness_bound(data.mip_dual_bound),
    );
}

fn build(problem: Problem<'_>) -> (Model<'_>, RowProblem) {
    let jobs = problem.jobs();
    // No schedule worth keeping leaves every worker idle before it ends.
    let horizon: u64 = problem.duration.iter().sum();
    let makespan_bound = problem.lower_bound().makespan;
    let latest: Vec<u64> = (0..jobs)
        .map(|j| horizon - problem.duration[j] - problem.tail[j])
        .collect();
    let weight = (horizon + 1) as f64;

    let mut milp = RowProblem::default();
    let mut columns: Vec<Col> = Vec::new();
    let mut y = Vec::with_capacity(jobs);
    for (j, &last) in latest.iter().enumerate() {
        let head = problem.head[j];
        let cost = |start: u64| {
            weight * (start + problem.duration[j]).saturating_sub(problem.due[j]) as f64
        };
        let mut job = Vec::new();
        for t in head..=last {
            // Summed over `t`, these add up to the cost of the chosen start.
            let value = if t == last {
                cost(t)
            } else {
                cost(t) - cost(t + 1)
            };
            let lower = if t == last { 1.0 } else { 0.0 };
            job.push(columns.len());
            columns.push(milp.add_integer_column(value, lower..=1.0));
        }
        y.push(job);
    }
    let makespan = milp.add_column(1.0, makespan_bound as f64..=horizon as f64);

    // Column of y[j][t], or the constant it is fixed to outside the window.
    let at = |j: JobId, t: i64| -> Result<Col, f64> {
        if t < problem.head[j] as i64 {
            Err(0.0)
        } else if t > latest[j] as i64 {
            Err(1.0)
        } else {
            Ok(columns[y[j][(t - problem.head[j] as i64) as usize]])
        }
    };

    for j in 0..jobs {
        for pair in y[j].windows(2) {
            milp.add_row(0.0.., [(columns[pair[1]], 1.0), (columns[pair[0]], -1.0)]);
        }
        for &before in &problem.preds[j] {
            for t in problem.head[j]..=latest[j] {
                let earlier = t as i64 - problem.duration[before] as i64;
                if let (Ok(after), Ok(first)) = (at(j, t as i64), at(before, earlier)) {
                    milp.add_row(..=0.0, [(after, 1.0), (first, -1.0)]);
                }
            }
        }
        if problem.succs[j].is_empty() {
            // completion = latest + duration - sum of y before the latest start.
            let mut row: Vec<(Col, f64)> = y[j][..y[j].len() - 1]
                .iter()
                .map(|&c| (columns[c], 1.0))
                .collect();
            row.push((makespan, 1.0));
            milp.add_row((latest[j] + problem.duration[j]) as f64.., row);
        }
    }
    let workers = problem.instance.workers as f64;
    for t in 0..horizon as i64 {
        let mut row = Vec::new();
        let mut fixed = 0.0;
        // Jobs of no duration never occupy a worker.
        for j in (0..jobs).filter(|&j| problem.duration[j] > 0) {
            // Running at t: started by t but not by t - duration.
            for (value, sign) in [
                (at(j, t), 1.0),
                (at(j, t - problem.duration[j] as i64), -1.0),
            ] {
                match value {
                    Ok(column) => row.push((column, sign)),
                    Err(constant) => fixed += sign * constant,
                }
            }
        }
        if !row.is_empty() {
            milp.add_row(..=workers - fixed, row);
        }
    }
    (
        Model {
            problem,
            horizon,
            y,
        },
        milp,
    )
}

fn check(status: c_int, what: &str) -> Result<(), Error> {
    if status == highs_sys::STATUS_ERROR {
        Err(Error::Solver(format!("HiGHS rejected {what}")))
    } else {
        Ok(())
    }
}

/// Returns no frames if HiGHS finds no schedule within the time limit.
pub fn highs(instance: &Instance, params: &Params, clock: Clock) -> Result<Vec<Frame>, Error> {
    let (model, milp) = build(Problem::new(instance)?);
    let mut highs = milp.optimise(Sense::Minimise);
    highs.make_quiet();
    highs.set_option("threads", 1);
    highs.set_option("parallel", "off");
    highs.set_option("random_seed", (params.seed % i32::MAX as u64) as i32);
    highs.set_option("mip_rel_gap", 0.0);
    // The objective is integral, so a gap below 1 proves optimality.
    highs.set_option("mip_abs_gap", 0.999);
    if let Some(limit) = params.time_limit_ms {
        // Building the model counts against the limit.
        let left = limit.saturating_sub(clock());
        highs.set_option("time_limit", left as f64 / 1000.0);
    }

    let mut context = Context {
        model,
        recorder: Recorder::new(),
        scratch: Scratch::default(),
        clock,
    };
    let pointer = highs.as_mut_ptr();
    // SAFETY: `context` outlives the solve, and is only touched by the callback
    // until the callback is stopped.
    unsafe {
        check(
            highs_sys::Highs_setCallback(pointer, Some(on_improvement), (&raw mut context).cast()),
            "the callback",
        )?;
        check(
            highs_sys::Highs_startCallback(
                pointer,
                highs_sys::kHighsCallbackMipImprovingSolution as c_int,
            ),
            "the callback",
        )?;
    }
    let mut solved = highs
        .try_solve()
        .map_err(|e| Error::Solver(format!("HiGHS: {e:?}")))?;
    // SAFETY: the pointer belongs to `solved`, which is alive.
    unsafe {
        highs_sys::Highs_stopCallback(
            solved.as_mut_ptr(),
            highs_sys::kHighsCallbackMipImprovingSolution as c_int,
        );
    }

    let status = solved.status();
    let proven_optimal = status == HighsModelStatus::Optimal;
    let info = |name: &CStr| solved.double_info_value(name).unwrap_or(f64::NEG_INFINITY);
    let nodes = solved.int_info_value(c"mip_node_count").unwrap_or(0).max(0) as u64;
    let mut bound = context.model.lateness_bound(info(c"mip_dual_bound"));
    if solved.primal_solution_status() == HighsSolutionStatus::Feasible {
        let order = context.model.order(solved.get_solution().columns());
        let objective = context.model.problem.evaluate(&order, &mut context.scratch);
        context
            .recorder
            .offer(&order, objective, clock(), nodes, bound);
    }
    if proven_optimal {
        bound = context.recorder.best().total_lateness;
    }
    let end = End {
        time_ms: clock(),
        work: nodes,
        bound,
        proven_optimal,
    };
    context
        .recorder
        .finish(&context.model.problem, "nodes", end)
}
