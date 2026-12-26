use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use scheduling_api::{Config, MAX_BODY_BYTES, router, router_with};
use scheduling_core::{Frame, Instance, Job, Precedence, SolveStatus, Solved, decode};
use scheduling_solvers::{Clock, Error, Params};
use serde_json::{Value, json};
use tower::ServiceExt;

const SAMPLE: &str = include_str!("../../../data/sample.json");
const ORIGIN: &str = "https://example.github.io";

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let response = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let body = to_bytes(body, usize::MAX).await.unwrap().to_vec();
    (parts.status, parts.headers, body)
}

async fn post(app: &Router, path: &str, body: impl Into<String>) -> (StatusCode, Value) {
    let request = Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.into()))
        .unwrap();
    let (status, _, body) = send(app, request).await;
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn solved(app: &Router, instance: &str) -> Solved {
    let (status, body) = post(app, "/solve", instance).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    serde_json::from_value(body).unwrap()
}

fn app() -> Router {
    router(&Config::default())
}

fn instance(workers: usize, jobs: usize, duration: u32, due: u32) -> Instance {
    Instance {
        workers,
        jobs: vec![Job { duration, due }; jobs],
        precedences: Vec::new(),
    }
}

fn text(instance: &Instance) -> String {
    serde_json::to_string(instance).unwrap()
}

#[tokio::test]
async fn health_and_limits() {
    let get = |path| Request::get(path).body(Body::empty()).unwrap();
    let (status, _, body) = send(&app(), get("/health")).await;
    assert_eq!((status, body), (StatusCode::OK, b"ok".to_vec()));
    let (status, _, body) = send(&app(), get("/limits")).await;
    assert_eq!(status, StatusCode::OK);
    let served: Value = serde_json::from_slice(&body).unwrap();
    let file: Value = serde_json::from_str(include_str!("../../../data/limits.json")).unwrap();
    assert_eq!(served, file);
}

#[tokio::test]
async fn solves_the_sample_to_optimality() {
    let solved = solved(&app(), SAMPLE).await;
    assert_eq!(solved.status, SolveStatus::Optimal);
    let instance: Instance = serde_json::from_str(SAMPLE).unwrap();
    for frame in &solved.frames {
        let objective = decode(&instance, &frame.solution).unwrap().objective;
        assert_eq!(
            (frame.objective, frame.makespan),
            (objective.total_lateness, objective.makespan)
        );
    }
    let last = solved.frames.last().unwrap();
    assert_eq!(last.bound, Some(last.objective));
}

#[tokio::test]
async fn a_cycle_is_infeasible() {
    let mut cyclic = instance(1, 2, 1, 1);
    cyclic.precedences = vec![
        Precedence {
            before: 0,
            after: 1,
        },
        Precedence {
            before: 1,
            after: 0,
        },
    ];
    let answer = solved(&app(), &text(&cyclic)).await;
    assert_eq!(answer.status, SolveStatus::Infeasible);
    assert!(answer.frames.is_empty());
    let (_, body) = post(&app(), "/validate", text(&cyclic)).await;
    assert_eq!(body["valid"], false);
}

#[tokio::test]
async fn validates() {
    let (status, body) = post(&app(), "/validate", SAMPLE).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "valid": true, "errors": [] }));
}

#[tokio::test]
async fn enforces_size_limits() {
    let mut many_edges = instance(1, 2, 1, 1);
    many_edges.precedences = vec![
        Precedence {
            before: 0,
            after: 1
        };
        138
    ];
    let too_big = [
        instance(7, 1, 1, 1),
        instance(1, 121, 1, 1),
        instance(1, 1, 11, 1),
        instance(1, 1, 1, 369),
        instance(1, 0, 1, 1),
        many_edges,
    ];
    for instance in &too_big {
        let (status, body) = post(&app(), "/solve", text(instance)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert!(body["error"].is_string());
        let (status, body) = post(&app(), "/validate", text(instance)).await;
        assert_eq!((status, &body["valid"]), (StatusCode::OK, &json!(false)));
    }
}

#[tokio::test]
async fn rejects_bad_requests() {
    let unknown_job = r#"{"workers":1,"jobs":[{"duration":1,"due":1}],
        "precedences":[{"before":0,"after":5}]}"#;
    let no_workers = r#"{"workers":0,"jobs":[{"duration":1,"due":1}]}"#;
    let huge = " ".repeat(MAX_BODY_BYTES + 1);
    for path in ["/solve", "/validate"] {
        let (status, body) = post(&app(), path, "{").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body["error"].is_string());
        let (status, _) = post(&app(), path, huge.clone()).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    }
    for instance in [unknown_job, no_workers] {
        let (status, _) = post(&app(), "/solve", instance).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
}

#[tokio::test]
async fn the_time_limit_stops_a_large_solve() {
    let config = Config {
        time_limit: Duration::from_millis(1),
        ..Config::default()
    };
    let answer = solved(&router(&config), &text(&instance(6, 120, 10, 1))).await;
    assert!(matches!(
        answer.status,
        SolveStatus::Unknown | SolveStatus::Feasible | SolveStatus::Optimal
    ));
}

static RELEASE: AtomicBool = AtomicBool::new(false);

fn stuck(_: &Instance, _: &Params, _: Clock) -> Result<Vec<Frame>, Error> {
    while !RELEASE.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(Vec::new())
}

/// On the single-threaded test runtime, a solver run on the async thread would
/// hang this test.
#[tokio::test]
async fn deadline_and_concurrency() {
    let config = Config {
        deadline: Duration::from_millis(50),
        ..Config::default()
    };
    let app = router_with(&config, stuck);
    assert_eq!(solved(&app, SAMPLE).await.status, SolveStatus::Unknown);
    // The abandoned solver still holds the only slot.
    let (status, _) = post(&app, "/solve", SAMPLE).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, _) = post(&app, "/validate", SAMPLE).await;
    assert_eq!(status, StatusCode::OK);

    RELEASE.store(true, Ordering::SeqCst);
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        if post(&app, "/solve", SAMPLE).await.0 == StatusCode::OK {
            return;
        }
    }
    panic!("the slot was never released");
}

#[tokio::test]
async fn a_solver_failure_is_a_500() {
    fn failing(_: &Instance, _: &Params, _: Clock) -> Result<Vec<Frame>, Error> {
        Err(Error::Solver("details stay on the server".into()))
    }
    let app = router_with(&Config::default(), failing);
    let (status, body) = post(&app, "/solve", SAMPLE).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body, json!({ "error": "the solver failed" }));
}

#[tokio::test]
async fn cors_allows_only_the_configured_origin() {
    let config =
        Config::from_vars(|name| (name == "ALLOWED_ORIGIN").then(|| format!("{ORIGIN}/"))).unwrap();
    let app = router(&config);
    let preflight = |origin: &str| {
        Request::options("/solve")
            .header(header::ORIGIN, origin)
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
            .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "content-type")
            .body(Body::empty())
            .unwrap()
    };
    let allowed = |headers: &HeaderMap| headers.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).cloned();

    // The browser compares this header with its own origin.
    let (_, headers, _) = send(&app, preflight(ORIGIN)).await;
    assert_eq!(allowed(&headers).unwrap(), ORIGIN);
    let (_, headers, _) = send(&app, preflight("https://evil.example")).await;
    assert_ne!(allowed(&headers).unwrap(), "https://evil.example");

    // Errors must be readable by the page too.
    let request = Request::post("/solve")
        .header(header::ORIGIN, ORIGIN)
        .body(Body::empty())
        .unwrap();
    let (status, headers, _) = send(&app, request).await;
    assert!(status.is_client_error());
    assert_eq!(allowed(&headers).unwrap(), ORIGIN);

    let (_, headers, _) = send(&router(&Config::default()), preflight(ORIGIN)).await;
    assert_eq!(allowed(&headers), None);
}

#[test]
fn rejects_bad_configuration() {
    for (name, value) in [
        ("ALLOWED_ORIGIN", "*"),
        ("ALLOWED_ORIGIN", "example.com"),
        ("ALLOWED_ORIGIN", "https://example.com/app"),
        ("SOLVE_TIME_LIMIT_MS", "0"),
        ("SOLVE_TIME_LIMIT_MS", "60000"),
        ("MAX_CONCURRENT_SOLVES", "many"),
    ] {
        let config = Config::from_vars(|n| (n == name).then(|| value.to_string()));
        assert!(config.is_err(), "{name}={value}");
    }
    assert_eq!(Config::from_vars(|_| None).unwrap(), Config::default());
}
