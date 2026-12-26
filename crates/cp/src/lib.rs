//! Constraint programming with Pumpkin, a lazy clause generation solver.
//!
//! Each job has an integer start time, the workers are one cumulative
//! constraint, and the objective is `lateness * (horizon + 1) + makespan`, which
//! orders solutions lexicographically.

use std::ops::ControlFlow;

use pumpkin_conflict_resolvers::resolvers::ResolutionResolver;
use pumpkin_constraints::{cumulative, less_than_or_equals};
use pumpkin_core::branching::Brancher;
use pumpkin_core::branching::branchers::dynamic_brancher::DynamicBrancher;
use pumpkin_core::branching::branchers::independent_variable_value_brancher::IndependentVariableValueBrancher;
use pumpkin_core::branching::value_selection::InDomainMin;
use pumpkin_core::branching::variable_selection::Smallest;
use pumpkin_core::optimisation::OptimisationDirection;
use pumpkin_core::optimisation::linear_sat_unsat::LinearSatUnsat;
use pumpkin_core::options::SolverOptions;
use pumpkin_core::rand::SeedableRng;
use pumpkin_core::rand::rngs::SmallRng;
use pumpkin_core::results::{
    OptimisationResult, ProblemSolution, SatisfactionResult, SolutionReference,
};
use pumpkin_core::termination::TimeBudget;
use pumpkin_core::variables::{DomainId, TransformableVariable};
use pumpkin_core::{DefaultBrancher, Duration, Solver};
use scheduling_core::{Frame, Instance};
use scheduling_solvers::{Clock, Error, Incumbents, Outcome, Params};

/// Stands for "no time limit".
const UNLIMITED_MS: u64 = 1 << 40;

/// Returns no frames if no schedule is found within the time limit. Ignores
/// `Params::max_evaluations`.
pub fn pumpkin(instance: &Instance, params: &Params, clock: Clock) -> Result<Vec<Frame>, Error> {
    let mut incumbents = Incumbents::new(instance)?;
    let bound = incumbents.lateness_bound();
    let jobs = instance.jobs.len();
    if jobs == 0 {
        incumbents.offer(&[], clock(), 0, bound);
        let outcome = Outcome {
            time_ms: clock(),
            work: 0,
            bound,
            proven_optimal: true,
        };
        return incumbents.finish("solutions", outcome);
    }

    let too_large = || Error::Solver("the instance is too large for Pumpkin".into());
    let horizon: u64 = instance.jobs.iter().map(|j| u64::from(j.duration)).sum();
    // The largest objective, which has to fit Pumpkin's 32-bit integers.
    let largest = (jobs as u64)
        .checked_mul(horizon)
        .and_then(|l| l.checked_mul(horizon + 1))
        .and_then(|l| l.checked_add(horizon))
        .and_then(|l| i32::try_from(l).ok())
        .filter(|&l| l <= i32::MAX / 2)
        .ok_or_else(too_large)?;
    let horizon = horizon as i32;
    let durations: Vec<i32> = instance.jobs.iter().map(|j| j.duration as i32).collect();

    let mut solver = Solver::with_options(SolverOptions {
        random_generator: SmallRng::seed_from_u64(params.seed),
        ..SolverOptions::default()
    });
    let tag = solver.new_constraint_tag();
    let starts: Vec<DomainId> = durations
        .iter()
        .map(|&p| solver.new_bounded_integer(0, horizon - p))
        .collect();
    // Jobs of no duration never occupy a worker, and Pumpkin's cumulative does
    // not terminate when given one.
    let busy: Vec<usize> = (0..jobs).filter(|&j| durations[j] > 0).collect();
    if !busy.is_empty() {
        solver
            .add_constraint(cumulative(
                busy.iter().map(|&j| starts[j]).collect::<Vec<_>>(),
                busy.iter().map(|&j| durations[j]).collect::<Vec<_>>(),
                vec![1; busy.len()],
                instance.workers.min(jobs) as i32,
                tag,
            ))
            .post();
    }
    for p in &instance.precedences {
        let terms = vec![starts[p.before].scaled(1), starts[p.after].scaled(-1)];
        solver
            .add_constraint(less_than_or_equals(terms, -durations[p.before], tag))
            .post();
    }
    let makespan = solver.new_bounded_integer(incumbents.makespan_bound() as i32, horizon);
    let objective = solver.new_bounded_integer(0, largest);
    let mut total = vec![makespan.scaled(1), objective.scaled(-1)];
    // Everything that is not a start time.
    let mut others = vec![makespan, objective];
    for (j, job) in instance.jobs.iter().enumerate() {
        let late = solver.new_bounded_integer(0, horizon);
        total.push(late.scaled(horizon + 1));
        others.push(late);
        // No job ends after the horizon, so a later due time changes nothing.
        let due = job.due.min(horizon as u32) as i32;
        for (above, limit) in [(late, due - durations[j]), (makespan, -durations[j])] {
            let terms = vec![starts[j].scaled(1), above.scaled(-1)];
            solver
                .add_constraint(less_than_or_equals(terms, limit, tag))
                .post();
        }
    }
    solver
        .add_constraint(less_than_or_equals(total, 0, tag))
        .post();

    let mut brancher = solver.default_brancher();
    let mut resolver = ResolutionResolver::default();
    let left = params
        .time_limit_ms
        .unwrap_or(UNLIMITED_MS)
        .saturating_sub(clock());
    let mut termination = TimeBudget::starting_now(Duration::from_millis(left));
    let mut solutions = 0;
    let values = |solution: &dyn Fn(DomainId) -> i32| -> Vec<u64> {
        starts.iter().map(|&s| solution(s) as u64).collect()
    };
    // Pumpkin's default search can spend the whole limit before it finds any
    // schedule, depending on the seed. Starting the earliest job first finds one
    // without backtracking, which the default search then starts from.
    let mut first = DynamicBrancher::new(vec![
        Box::new(IndependentVariableValueBrancher::new(
            Smallest::new(&starts),
            InDomainMin,
        )),
        Box::new(IndependentVariableValueBrancher::new(
            Smallest::new(&others),
            InDomainMin,
        )),
    ]);
    if let SatisfactionResult::Satisfiable(found) =
        solver.satisfy(&mut first, &mut termination, &mut resolver)
    {
        let solution = found.solution();
        solutions += 1;
        let start = values(&|s| solution.get_integer_value(s));
        incumbents.offer(&start, clock(), solutions, bound);
        brancher.on_solution(solution);
    }
    let callback =
        |_: &Solver, solution: SolutionReference, _: &DefaultBrancher, _: &ResolutionResolver| {
            solutions += 1;
            let start = values(&|s| solution.get_integer_value(s));
            incumbents.offer(&start, clock(), solutions, bound);
            ControlFlow::<()>::Continue(())
        };
    let result = solver.optimise(
        &mut brancher,
        &mut termination,
        &mut resolver,
        LinearSatUnsat::new(OptimisationDirection::Minimise, objective, callback),
    );
    let proven_optimal = match result {
        OptimisationResult::Optimal(solution) => {
            let start = values(&|s| solution.get_integer_value(s));
            incumbents.offer(&start, clock(), solutions, bound);
            true
        }
        _ => false,
    };
    let outcome = Outcome {
        time_ms: clock(),
        work: solutions,
        bound,
        proven_optimal,
    };
    incumbents.finish("solutions", outcome)
}
