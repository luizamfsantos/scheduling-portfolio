//! Starting and stopping runs: the Web Worker and the API.

use gloo_net::http::Request;
use gloo_timers::callback::Timeout;
use scheduling_core::{Frame, Instance, SolveStatus, Solved};
use scheduling_frontend::mock;
use scheduling_frontend::protocol::{self, LocalSolver, Reply};
use scheduling_frontend::runs::verify;
use wasm_bindgen::prelude::*;
use web_sys::{AbortController, Event, MessageEvent, Worker};

/// Base URL of the API, fixed at build time. Without it HiGHS is mocked.
pub fn api_url() -> Option<&'static str> {
    option_env!("SCHEDULING_API_URL")
        .map(|url| url.trim_end_matches('/'))
        .filter(|url| !url.is_empty())
}

pub const SLOW_AFTER_MS: u32 = 5_000;
const GIVE_UP_AFTER_MS: u32 = 30_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Solver {
    Annealing,
    Grasp,
    Highs,
    Pumpkin,
}

impl Solver {
    pub const ALL: [Self; 4] = [Self::Annealing, Self::Grasp, Self::Pumpkin, Self::Highs];

    pub fn name(self) -> &'static str {
        match self {
            Self::Annealing => "Annealing",
            Self::Grasp => "GRASP",
            Self::Highs => "HiGHS",
            Self::Pumpkin => "Pumpkin (CP)",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Annealing | Self::Grasp | Self::Pumpkin => "in your browser",
            Self::Highs => "server",
        }
    }
}

/// Stops its worker when dropped.
pub struct LocalRun {
    worker: Worker,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _error: Closure<dyn FnMut(Event)>,
}

impl Drop for LocalRun {
    fn drop(&mut self) {
        self.worker.set_onmessage(None);
        self.worker.set_onerror(None);
        self.worker.terminate();
    }
}

pub fn run_local(
    solver: LocalSolver,
    instance: Instance,
    on_reply: impl Fn(Reply) + Clone + 'static,
) -> Result<LocalRun, String> {
    let worker = Worker::new("./worker_loader.js")
        .map_err(|_| "This browser could not start a Web Worker.".to_string())?;
    let request = protocol::Request {
        solver,
        instance,
        seed: js_sys::Date::now() as u64,
    };
    let request = serde_json::to_string(&request).map_err(|e| e.to_string())?;
    let target = worker.clone();
    let reply = on_reply.clone();
    let message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let parsed = event
            .data()
            .as_string()
            .and_then(|json| serde_json::from_str::<Reply>(&json).ok());
        match parsed {
            Some(Reply::Ready) => {
                if target.post_message(&JsValue::from_str(&request)).is_err() {
                    reply(Reply::Error("Could not reach the solver worker.".into()));
                }
            }
            Some(other) => reply(other),
            None => reply(Reply::Error("Unreadable reply from the worker.".into())),
        }
    });
    let error = Closure::<dyn FnMut(Event)>::new(move |_| {
        on_reply(Reply::Error("The solver worker crashed.".into()));
    });
    worker.set_onmessage(Some(message.as_ref().unchecked_ref()));
    worker.set_onerror(Some(error.as_ref().unchecked_ref()));
    Ok(LocalRun {
        worker,
        _message: message,
        _error: error,
    })
}

/// `POST {api}/solve` with an [`Instance`], answered by [`Solved`].
pub async fn highs(instance: Instance, abort: AbortController) -> Result<Vec<Frame>, String> {
    let Some(base) = api_url() else {
        gloo_timers::future::TimeoutFuture::new(1_200).await;
        return mock::highs(&instance).map_err(|e| e.to_string());
    };
    let signal = abort.signal();
    // Aborts the request if it is still pending; cancelled when dropped.
    let _give_up = Timeout::new(GIVE_UP_AFTER_MS, move || abort.abort());
    let unreachable = |_| {
        if signal.aborted() {
            format!(
                "The server did not answer within {} seconds.",
                GIVE_UP_AFTER_MS / 1000
            )
        } else {
            "The server cannot be reached.".to_string()
        }
    };
    let response = Request::post(&format!("{base}/solve"))
        .abort_signal(Some(&signal))
        .json(&instance)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(unreachable)?;
    if response.status() == 429 {
        return Err("The server is busy. Try again in a few seconds.".into());
    }
    if !response.ok() {
        return Err(format!(
            "The server returned an error ({}).",
            response.status()
        ));
    }
    let solved: Solved = response
        .json()
        .await
        .map_err(|_| "The server sent an unreadable answer.".to_string())?;
    match solved.status {
        SolveStatus::Infeasible => return Err("No schedule satisfies these precedences.".into()),
        SolveStatus::Unknown => {
            return Err("The server found no schedule within its time limit.".into());
        }
        SolveStatus::Optimal | SolveStatus::Feasible => {}
    }
    verify(&instance, &solved.frames)
        .map_err(|e| format!("The server sent an invalid run: {e}."))?;
    Ok(solved.frames)
}
