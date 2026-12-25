//! Web Worker that runs the in-browser solvers off the main thread.
//!
//! Pumpkin's frames arrive together when it stops.

use scheduling_cp::pumpkin;
use scheduling_frontend::mock;
use scheduling_frontend::protocol::{LocalSolver, Reply, Request};
use scheduling_solvers::Params;
use wasm_bindgen::prelude::*;
use web_sys::{DedicatedWorkerGlobalScope, MessageEvent};

/// The limit the measurements in `benchmarks/report.md` used.
const PUMPKIN_LIMIT_MS: u64 = 5_000;

fn post(scope: &DedicatedWorkerGlobalScope, reply: &Reply) {
    let json = serde_json::to_string(reply).expect("replies serialize");
    // Posting a string cannot fail to clone; nothing to do if the page is gone.
    let _ = scope.post_message(&JsValue::from_str(&json));
}

fn solve(scope: &DedicatedWorkerGlobalScope, request: Request) -> Result<(), String> {
    let started = js_sys::Date::now();
    let clock = move || (js_sys::Date::now() - started) as u64;
    let mut emit = |frame| post(scope, &Reply::Frame(frame));
    let solver = match request.solver {
        LocalSolver::Annealing => mock::annealing,
        LocalSolver::Grasp => mock::grasp,
        LocalSolver::Pumpkin => {
            let params = Params {
                seed: request.seed,
                time_limit_ms: Some(PUMPKIN_LIMIT_MS),
                ..Params::default()
            };
            let frames = pumpkin(&request.instance, &params, &clock).map_err(|e| e.to_string())?;
            if frames.is_empty() {
                return Err("Pumpkin found no schedule within its time limit.".into());
            }
            frames.into_iter().for_each(emit);
            return Ok(());
        }
    };
    solver(&request.instance, request.seed, &clock, &mut emit).map_err(|e| e.to_string())
}

fn main() {
    console_error_panic_hook::set_once();
    let scope: DedicatedWorkerGlobalScope = js_sys::global().unchecked_into();
    let inner = scope.clone();
    let handler = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let result = event
            .data()
            .as_string()
            .ok_or_else(|| "request is not a string".to_string())
            .and_then(|json| serde_json::from_str(&json).map_err(|e| e.to_string()))
            .and_then(|request| solve(&inner, request));
        post(
            &inner,
            &match result {
                Ok(()) => Reply::Done,
                Err(message) => Reply::Error(message),
            },
        );
    });
    scope.set_onmessage(Some(handler.as_ref().unchecked_ref()));
    handler.forget();
    post(&scope, &Reply::Ready);
}
