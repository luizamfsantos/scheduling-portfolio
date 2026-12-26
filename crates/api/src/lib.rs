//! HTTP API (HiGHS) for Cloud Run. See the crate's README for the contract.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use scheduling_core::{Error, Frame, Instance, SolveStatus, Solved, validate_instance};
use scheduling_solvers::{Clock, Params, highs};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tower_http::cors::CorsLayer;
use tower_http::timeout::TimeoutLayer;

const LIMITS_JSON: &str = include_str!("../../../data/limits.json");

/// Far above the largest instance within the limits, even pretty-printed.
pub const MAX_BODY_BYTES: usize = 64 * 1024;

/// The longest solver time limit accepted. The frontend gives up after 30 s.
const MAX_TIME_LIMIT_MS: u64 = 20_000;

/// The size limits of `data/limits.json` that the server enforces.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Limits {
    pub max_workers: usize,
    pub max_jobs: usize,
    pub max_precedences: usize,
    pub max_duration: u32,
    pub max_due: u32,
}

impl Limits {
    pub fn bundled() -> Self {
        serde_json::from_str(LIMITS_JSON).expect("data/limits.json is valid")
    }

    fn check(&self, instance: &Instance) -> Vec<String> {
        let mut errors = Vec::new();
        let mut at_most = |what: &str, value: usize, max: usize| {
            if value > max {
                errors.push(format!("{what}: {value}, the limit is {max}"));
            }
        };
        at_most("workers", instance.workers, self.max_workers);
        at_most("jobs", instance.jobs.len(), self.max_jobs);
        at_most(
            "precedences",
            instance.precedences.len(),
            self.max_precedences,
        );
        let longest = instance.jobs.iter().map(|j| j.duration).max();
        let latest = instance.jobs.iter().map(|j| j.due).max();
        at_most(
            "longest duration",
            longest.unwrap_or(0) as usize,
            self.max_duration as usize,
        );
        at_most(
            "latest due time",
            latest.unwrap_or(0) as usize,
            self.max_due as usize,
        );
        if instance.jobs.is_empty() {
            errors.push("there are no jobs".into());
        }
        errors
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The one origin browsers may call from. `None` allows no cross-origin use.
    pub allowed_origin: Option<HeaderValue>,
    /// Time limit given to the solver.
    pub time_limit: Duration,
    /// When to answer `unknown` if the solver has not returned. HiGHS can
    /// overrun its time limit.
    pub deadline: Duration,
    /// Solves running at once. Each can need several hundred MB.
    pub max_concurrent: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            allowed_origin: None,
            time_limit: Duration::from_secs(5),
            deadline: Duration::from_secs(20),
            max_concurrent: 1,
        }
    }
}

impl Config {
    /// Reads `ALLOWED_ORIGIN`, `SOLVE_TIME_LIMIT_MS` and `MAX_CONCURRENT_SOLVES`
    /// through `var`. Empty values count as unset.
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let var = |name| var(name).filter(|value| !value.is_empty());
        let number = |name, default: u64, max: u64| match var(name) {
            None => Ok(default),
            Some(text) => text
                .parse()
                .ok()
                .filter(|n| (1..=max).contains(n))
                .ok_or_else(|| format!("{name} must be a whole number from 1 to {max}")),
        };
        let mut config = Self::default();
        if let Some(origin) = var("ALLOWED_ORIGIN") {
            config.allowed_origin = Some(parse_origin(&origin)?);
        }
        let limit = number("SOLVE_TIME_LIMIT_MS", 5_000, MAX_TIME_LIMIT_MS)?;
        config.time_limit = Duration::from_millis(limit);
        config.deadline = Duration::from_millis((limit * 2 + 10_000).min(25_000));
        config.max_concurrent = number("MAX_CONCURRENT_SOLVES", 1, 64)? as usize;
        Ok(config)
    }
}

/// An origin is `scheme://host[:port]`: browsers send nothing after it.
fn parse_origin(text: &str) -> Result<HeaderValue, String> {
    let origin = text.strip_suffix('/').unwrap_or(text);
    origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
        .filter(|host| !host.is_empty() && !host.contains(['/', '*', '?', '#', ' ', ',']))
        .and_then(|_| HeaderValue::from_str(origin).ok())
        .ok_or_else(|| format!("ALLOWED_ORIGIN must be one origin like https://host, not {text:?}"))
}

/// The signature of [`scheduling_solvers::highs`], so tests can replace it.
pub type Solver = fn(&Instance, &Params, Clock) -> Result<Vec<Frame>, scheduling_solvers::Error>;

struct App {
    limits: Limits,
    solver: Solver,
    slots: Arc<Semaphore>,
    time_limit: Duration,
    deadline: Duration,
}

pub fn router(config: &Config) -> Router {
    router_with(config, highs)
}

pub fn router_with(config: &Config, solver: Solver) -> Router {
    let app = Arc::new(App {
        limits: Limits::bundled(),
        solver,
        slots: Arc::new(Semaphore::new(config.max_concurrent)),
        time_limit: config.time_limit,
        deadline: config.deadline,
    });
    let mut router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/limits", get(limits))
        .route("/validate", post(validate))
        .route("/solve", post(solve))
        .with_state(app)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        // Also bounds how long a slow upload can hold a connection.
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            config.deadline + Duration::from_secs(3),
        ));
    // Outermost, so that error responses carry the headers too.
    if let Some(origin) = &config.allowed_origin {
        router = router.layer(
            CorsLayer::new()
                .allow_origin(origin.clone())
                .allow_methods([Method::GET, Method::POST])
                .allow_headers([header::CONTENT_TYPE]),
        );
    }
    router
}

/// Every error response: `{ "error": "..." }`.
struct Failure(StatusCode, String);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let body = Json(BTreeMap::from([("error", self.1)]));
        match self.0 {
            StatusCode::TOO_MANY_REQUESTS => {
                (self.0, [(header::RETRY_AFTER, "5")], body).into_response()
            }
            status => (status, body).into_response(),
        }
    }
}

impl From<JsonRejection> for Failure {
    fn from(rejection: JsonRejection) -> Self {
        Self(rejection.status(), rejection.body_text())
    }
}

type Body = Result<Json<Instance>, JsonRejection>;

async fn limits() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/json")], LIMITS_JSON)
}

#[derive(Serialize)]
struct Validation {
    valid: bool,
    errors: Vec<String>,
}

async fn validate(State(app): State<Arc<App>>, body: Body) -> Result<Json<Validation>, Failure> {
    let Json(instance) = body?;
    let mut errors = app.limits.check(&instance);
    // Only look for cycles in graphs of a bounded size.
    if errors.is_empty() {
        errors.extend(validate_instance(&instance).err().map(|e| e.to_string()));
    }
    Ok(Json(Validation {
        valid: errors.is_empty(),
        errors,
    }))
}

async fn solve(State(app): State<Arc<App>>, body: Body) -> Result<Json<Solved>, Failure> {
    let Json(instance) = body?;
    let unprocessable = |message| Failure(StatusCode::UNPROCESSABLE_ENTITY, message);
    let errors = app.limits.check(&instance);
    if !errors.is_empty() {
        return Err(unprocessable(errors.join("; ")));
    }
    let empty = |status| {
        Json(Solved {
            status,
            frames: Vec::new(),
        })
    };
    match validate_instance(&instance) {
        Ok(()) => {}
        Err(Error::PrecedenceCycle(_)) => return Ok(empty(SolveStatus::Infeasible)),
        Err(error) => return Err(unprocessable(error.to_string())),
    }

    // Refuse rather than queue: a queued request would spend its time waiting.
    let slot = app.slots.clone().try_acquire_owned().map_err(|_| {
        Failure(
            StatusCode::TOO_MANY_REQUESTS,
            "the server is busy, try again shortly".into(),
        )
    })?;
    let solver = app.solver;
    let params = Params {
        time_limit_ms: Some(app.time_limit.as_millis() as u64),
        ..Params::default()
    };
    let task = tokio::task::spawn_blocking(move || {
        // Held until the solver returns, even if the request has been answered
        // or dropped: a blocking task cannot be cancelled.
        let _slot = slot;
        let started = Instant::now();
        solver(&instance, &params, &|| started.elapsed().as_millis() as u64)
    });
    let Ok(joined) = tokio::time::timeout(app.deadline, task).await else {
        return Ok(empty(SolveStatus::Unknown));
    };
    let frames = joined
        .map_err(|e| e.to_string())
        .and_then(|result| result.map_err(|e| e.to_string()))
        .map_err(|error| {
            eprintln!("solve failed: {error}");
            Failure(
                StatusCode::INTERNAL_SERVER_ERROR,
                "the solver failed".into(),
            )
        })?;
    let status = match frames.last() {
        None => SolveStatus::Unknown,
        Some(last) if last.counters.get("proven_optimal") == Some(&1) => SolveStatus::Optimal,
        Some(_) => SolveStatus::Feasible,
    };
    Ok(Json(Solved { status, frames }))
}
