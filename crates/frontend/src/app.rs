//! Page layout and state.

use leptos::prelude::*;
use leptos::task::spawn_local;
use scheduling_core::{Frame, Instance, decode};
use scheduling_frontend::checks::{Draft, Limits, check, job_name};
use scheduling_frontend::protocol::{LocalSolver, Reply};
use scheduling_frontend::runs::Precomputed;
use web_sys::AbortController;

use crate::chart::{Chart, reduced_motion};
use crate::solve::{self, LocalRun, SLOW_AFTER_MS, Solver, api_url};

const STEP_MS: u32 = 1_500;

/// A job being edited. `key` survives removals, unlike the position.
#[derive(Clone, Copy)]
struct JobRow {
    key: usize,
    duration: RwSignal<String>,
    due: RwSignal<String>,
}

/// A precedence between two job keys.
#[derive(Clone, Copy)]
struct EdgeRow {
    key: usize,
    before: RwSignal<usize>,
    after: RwSignal<usize>,
}

#[derive(Clone, Copy)]
struct Editor {
    workers: RwSignal<String>,
    jobs: RwSignal<Vec<JobRow>>,
    edges: RwSignal<Vec<EdgeRow>>,
    next_key: StoredValue<usize>,
    /// Owns the row signals, so they outlive the form that adds them.
    owner: StoredValue<Owner>,
}

impl Editor {
    fn sample() -> Self {
        let editor = Self {
            workers: RwSignal::new(String::new()),
            jobs: RwSignal::new(Vec::new()),
            edges: RwSignal::new(Vec::new()),
            next_key: StoredValue::new(0),
            owner: StoredValue::new(Owner::current().expect("called from a component")),
        };
        editor.load_sample();
        editor
    }

    fn key(self) -> usize {
        let key = self.next_key.get_value();
        self.next_key.set_value(key + 1);
        key
    }

    fn job(self, duration: u32, due: u32) -> JobRow {
        let key = self.key();
        self.owner.get_value().with(|| JobRow {
            key,
            duration: RwSignal::new(duration.to_string()),
            due: RwSignal::new(due.to_string()),
        })
    }

    fn edge(self, before: usize, after: usize) -> EdgeRow {
        let key = self.key();
        self.owner.get_value().with(|| EdgeRow {
            key,
            before: RwSignal::new(before),
            after: RwSignal::new(after),
        })
    }

    fn load_sample(self) {
        let sample: Instance = serde_json::from_str(include_str!("../../../data/sample.json"))
            .expect("bundled sample is valid");
        let jobs: Vec<_> = sample
            .jobs
            .iter()
            .map(|j| self.job(j.duration, j.due))
            .collect();
        let edges = sample
            .precedences
            .iter()
            .map(|p| self.edge(jobs[p.before].key, jobs[p.after].key))
            .collect();
        self.workers.set(sample.workers.to_string());
        self.jobs.set(jobs);
        self.edges.set(edges);
    }

    fn draft(self) -> Draft {
        let jobs = self.jobs.get();
        let position = |key: usize| jobs.iter().position(|j| j.key == key).unwrap_or(usize::MAX);
        Draft {
            workers: self.workers.get(),
            jobs: jobs
                .iter()
                .map(|j| (j.duration.get(), j.due.get()))
                .collect(),
            precedences: self
                .edges
                .get()
                .iter()
                .map(|e| (position(e.before.get()), position(e.after.get())))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Status {
    Idle,
    Running { slow: bool },
    Done,
    Failed(String),
}

enum Handle {
    /// Held so that dropping it stops the worker.
    Worker(#[allow(dead_code)] LocalRun),
    Request(AbortController),
}

#[derive(Clone, Copy)]
struct Run {
    frames: RwSignal<Vec<Frame>>,
    status: RwSignal<Status>,
    index: RwSignal<usize>,
    playing: RwSignal<bool>,
    /// Always show the newest frame (after Skip).
    follow: RwSignal<bool>,
    /// Bumped on every start and stop, so late answers are ignored.
    generation: StoredValue<u64>,
    handle: StoredValue<Option<Handle>, LocalStorage>,
}

impl Run {
    fn new() -> Self {
        Self {
            frames: RwSignal::new(Vec::new()),
            status: RwSignal::new(Status::Idle),
            index: RwSignal::new(0),
            playing: RwSignal::new(false),
            follow: RwSignal::new(false),
            generation: StoredValue::new(0),
            handle: StoredValue::new_local(None),
        }
    }

    /// Stops any work in progress and returns the number of the next run.
    fn stop(self) -> u64 {
        self.generation.update_value(|g| *g += 1);
        self.handle.update_value(|handle| {
            if let Some(Handle::Request(abort)) = handle.take() {
                abort.abort();
            }
        });
        self.generation.get_value()
    }

    fn reset(self) {
        self.stop();
        self.frames.set(Vec::new());
        self.index.set(0);
        self.playing.set(false);
        self.follow.set(false);
        self.status.set(Status::Idle);
    }

    fn push(self, new: Vec<Frame>) {
        let first = self.frames.with_untracked(Vec::is_empty);
        self.frames.update(|frames| frames.extend(new));
        if first {
            if reduced_motion() {
                self.follow.set(true);
            } else {
                self.playing.set(true);
            }
        }
        if self.follow.get_untracked() {
            self.skip();
        }
    }

    fn skip(self) {
        self.follow.set(true);
        self.playing.set(false);
        let last = self.frames.with_untracked(|f| f.len().saturating_sub(1));
        self.index.set(last);
    }

    fn toggle_play(self) {
        self.follow.set(false);
        if self.playing.get_untracked() {
            self.playing.set(false);
            return;
        }
        let last = self.frames.with_untracked(|f| f.len().saturating_sub(1));
        if self.index.get_untracked() >= last {
            self.index.set(0);
        }
        self.playing.set(true);
    }

    fn tick(self) {
        if !self.playing.get_untracked() {
            return;
        }
        let index = self.index.get_untracked();
        if index + 1 < self.frames.with_untracked(Vec::len) {
            self.index.set(index + 1);
        } else if !matches!(self.status.get_untracked(), Status::Running { .. }) {
            self.playing.set(false);
        }
    }

    fn start(self, solver: Solver, instance: Instance, saved: Option<Precomputed>) {
        self.reset();
        let run = self.generation.get_value();
        let current = move || self.generation.get_value() == run;
        self.status.set(Status::Running { slow: false });
        set_timeout(
            move || {
                if current() && matches!(self.status.get_untracked(), Status::Running { .. }) {
                    self.status.set(Status::Running { slow: true });
                }
            },
            std::time::Duration::from_millis(SLOW_AFTER_MS.into()),
        );
        match solver {
            Solver::Annealing | Solver::Grasp => {
                let local = if solver == Solver::Grasp {
                    LocalSolver::Grasp
                } else {
                    LocalSolver::Annealing
                };
                let reply = move |reply| {
                    if !current() {
                        return;
                    }
                    match reply {
                        Reply::Ready => {}
                        Reply::Frame(frame) => self.push(vec![frame]),
                        Reply::Done => self.status.set(Status::Done),
                        Reply::Error(message) => self.status.set(Status::Failed(message)),
                    }
                };
                match solve::run_local(local, instance, reply) {
                    Ok(handle) => self.handle.set_value(Some(Handle::Worker(handle))),
                    Err(message) => self.status.set(Status::Failed(message)),
                }
            }
            Solver::Highs => {
                let Ok(abort) = AbortController::new() else {
                    self.status
                        .set(Status::Failed("This browser is not supported.".into()));
                    return;
                };
                self.handle.set_value(Some(Handle::Request(abort.clone())));
                spawn_local(async move {
                    let result = solve::highs(instance, abort).await;
                    if !current() {
                        return;
                    }
                    match result {
                        Ok(frames) => {
                            self.status.set(Status::Done);
                            self.push(frames);
                        }
                        Err(message) => self.status.set(Status::Failed(message)),
                    }
                });
            }
            Solver::CpSat | Solver::Gurobi => {
                if let Some(saved) = saved {
                    self.status.set(Status::Done);
                    self.push(saved.frames);
                }
            }
        }
    }
}

#[component]
pub fn App() -> impl IntoView {
    let limits = Limits::mock();
    let editor = Editor::sample();
    let run = Run::new();
    let solver = RwSignal::new(Solver::Annealing);
    let report = Memo::new(move |_| check(&editor.draft(), &limits));
    let saved = RwSignal::new(None::<(Solver, Result<Precomputed, String>)>);
    // The saved run of the selected solver, once loaded.
    let loaded = Memo::new(move |_| {
        saved.with(|s| match s {
            Some((of, Ok(run))) if *of == solver.get() => Some(Saved(run.clone())),
            _ => None,
        })
    });
    let instance = Memo::new(move |_| {
        if solver.get().precomputed_file().is_some() {
            loaded.get().map(|s| s.0.instance)
        } else {
            report.get().instance
        }
    });
    let input = Memo::new(move |_| (solver.get(), report.get().instance));

    // Results belong to one input and solver.
    Effect::new(move |_| {
        // Read, not just `track`: an unread memo never computes, so never changes.
        input.with(|_| ());
        run.reset();
    });
    Effect::new(move |_| {
        let chosen = solver.get();
        saved.set(None);
        if let Some(file) = chosen.precomputed_file() {
            spawn_local(async move {
                let result = solve::precomputed(file).await;
                if solver.get_untracked() == chosen {
                    saved.set(Some((chosen, result)));
                }
            });
        }
    });
    let ticker = set_interval_with_handle(
        move || run.tick(),
        std::time::Duration::from_millis(STEP_MS.into()),
    );
    on_cleanup(move || {
        if let Ok(ticker) = ticker {
            ticker.clear();
        }
    });

    let start = move || {
        if let Some(instance) = instance.get_untracked() {
            let saved = loaded.get_untracked().map(|s| s.0);
            run.start(solver.get_untracked(), instance, saved);
        }
    };
    let running = move || matches!(run.status.get(), Status::Running { .. });
    let frame = Memo::new(move |_| run.frames.with(|f| f.get(run.index.get()).cloned()));
    let schedule = Memo::new(move |_| {
        let frame = frame.get()?;
        instance.with_untracked(|i| decode(i.as_ref()?, &frame.solution).ok())
    });
    let span = Memo::new(move |_| {
        run.frames
            .with(|f| f.iter().map(|f| f.makespan).max().unwrap_or(0))
    });

    view! {
        <header>
            <h1>"Scheduling, one improvement at a time"</h1>
            <p>
                "Assign jobs to identical workers and choose the order on each. Every job has a "
                <b>"duration"</b> " and a " <b>"due time"</b> ". A " <b>"precedence"</b>
                " A → B means B cannot start until A has finished, on any worker. Workers run one
                job at a time, without interruption."
            </p>
            <p>
                "The goal is the least " <b>"total lateness"</b>
                " (time past due, summed over jobs), then the shortest " <b>"makespan"</b>
                " (when the last job ends). Pick a solver and watch it improve the schedule."
            </p>
        </header>
        <main>
            <section aria-labelledby="solver-title">
                <h2 id="solver-title">"Solver"</h2>
                <div class="solvers" role="radiogroup" aria-labelledby="solver-title">
                    {Solver::ALL
                        .into_iter()
                        .map(|s| {
                            view! {
                                <label class:selected=move || solver.get() == s>
                                    <input
                                        type="radio"
                                        name="solver"
                                        prop:checked=move || solver.get() == s
                                        on:change=move |_| solver.set(s)
                                    />
                                    <span>{s.name()}</span>
                                    <small>{s.tag()}</small>
                                </label>
                            }
                        })
                        .collect_view()}
                </div>
                <Show when=move || matches!(solver.get(), Solver::Annealing | Solver::Grasp)>
                    <p class="note">"Demo solver: a simple stand-in until the real one is ready."</p>
                </Show>
                <Show when=move || solver.get() == Solver::Highs && api_url().is_none()>
                    <p class="note mock">
                        "Mock data: no server is configured, so these are not HiGHS results."
                    </p>
                </Show>
            </section>

            <Show
                when=move || solver.get().precomputed_file().is_none()
                fallback=move || view! { <SavedInput solver=solver saved=saved /> }
            >
                <Inputs editor=editor limits=limits />
                <section aria-live="polite">
                    {move || {
                        let report = report.get();
                        view! {
                            {report
                                .difficulty
                                .map(|d| {
                                    view! {
                                        <p>
                                            "Difficulty: "
                                            <span class=format!(
                                                "badge {}",
                                                d.label().to_lowercase(),
                                            )>{d.label()}</span>
                                        </p>
                                    }
                                })}
                            <ul class="errors">
                                {report.errors.into_iter().map(|e| view! { <li>{e}</li> }).collect_view()}
                            </ul>
                            <ul class="warnings">
                                {report
                                    .warnings
                                    .into_iter()
                                    .map(|w| view! { <li>{w}</li> })
                                    .collect_view()}
                            </ul>
                        }
                    }}
                </section>
            </Show>

            <section class="results" aria-labelledby="results-title">
                <h2 id="results-title">"Schedule"</h2>
                <div class="controls">
                    <button
                        class="primary"
                        disabled=move || instance.get().is_none() || running()
                        on:click=move |_| start()
                    >
                        {move || {
                            if solver.get().precomputed_file().is_some() {
                                "Show saved run"
                            } else {
                                "Solve"
                            }
                        }}
                    </button>
                    <button
                        disabled=move || run.frames.with(Vec::is_empty)
                        on:click=move |_| run.toggle_play()
                    >
                        {move || if run.playing.get() { "Pause" } else { "Play" }}
                    </button>
                    <button
                        disabled=move || run.frames.with(Vec::is_empty)
                        on:click=move |_| run.skip()
                    >
                        "Skip"
                    </button>
                    <Show when=running>
                        <button on:click=move |_| {
                            run.stop();
                            run.status.set(Status::Idle);
                        }>"Cancel"</button>
                    </Show>
                </div>
                <div role="status">
                    {move || match run.status.get() {
                        Status::Running { slow: false } => Some(view! { <p>"Solving…"</p> }.into_any()),
                        Status::Running { slow: true } => {
                            Some(
                                view! {
                                    <p class="note">
                                        "Still working. A server that has been idle can take a while to
                                        start. You can keep waiting or cancel."
                                    </p>
                                }
                                    .into_any(),
                            )
                        }
                        Status::Failed(message) => {
                            Some(
                                view! {
                                    <div class="failure">
                                        <p>{message}</p>
                                        <button on:click=move |_| start()>"Try again"</button>
                                        <Show when=move || solver.get() == Solver::Highs>
                                            <button on:click=move |_| {
                                                solver.set(Solver::Annealing)
                                            }>"Switch to Annealing"</button>
                                        </Show>
                                    </div>
                                }
                                    .into_any(),
                            )
                        }
                        Status::Idle | Status::Done => None,
                    }}
                </div>
                <Metrics frame=frame run=run />
                {move || {
                    instance
                        .get()
                        .map(|instance| {
                            view! {
                                <Chart instance=instance.clone() schedule=schedule span=span />
                                <p class="legend">
                                    <span class="key job-key"></span>
                                    "on time"
                                    <span class="key late-key"></span>
                                    "late"
                                    <span class="key wait-key"></span>
                                    "waiting"
                                    <span class="arrow-key">"→"</span>
                                    "precedence"
                                </p>
                                <Table instance=instance schedule=schedule />
                            }
                        })
                }}
            </section>
        </main>
    }
}

/// `Memo` needs equality; a saved run is identified by its contents.
#[derive(Clone)]
struct Saved(Precomputed);

impl PartialEq for Saved {
    fn eq(&self, other: &Self) -> bool {
        self.0.instance == other.0.instance && self.0.frames == other.0.frames
    }
}

#[component]
fn SavedInput(
    solver: RwSignal<Solver>,
    saved: RwSignal<Option<(Solver, Result<Precomputed, String>)>>,
) -> impl IntoView {
    view! {
        <section class="precomputed">
            <h2>"Precomputed"</h2>
            <p>
                "This is a saved run of " {move || solver.get().name()}
                " on a fixed instance. It is not solved live, so custom inputs are not available."
            </p>
            {move || match saved.get() {
                None => view! { <p>"Loading…"</p> }.into_any(),
                Some((_, Err(message))) => view! { <p class="failure">{message}</p> }.into_any(),
                Some((of, Ok(run))) => {
                    view! {
                        {run
                            .mock
                            .then(|| {
                                view! {
                                    <p class="note mock">
                                        "Mock data: placeholder frames, not real " {of.name()}
                                        " results."
                                    </p>
                                }
                            })}
                        <p>
                            {format!(
                                "{} workers, {} jobs, {} precedences.",
                                run.instance.workers,
                                run.instance.jobs.len(),
                                run.instance.precedences.len(),
                            )}
                        </p>
                    }
                        .into_any()
                }
            }}
        </section>
    }
}

#[component]
fn Inputs(editor: Editor, limits: Limits) -> impl IntoView {
    let options = move |selected: RwSignal<usize>| {
        move || {
            editor
                .jobs
                .get()
                .into_iter()
                .enumerate()
                .map(|(i, job)| {
                    view! {
                        <option value=job.key selected=job.key == selected.get_untracked()>
                            {job_name(i)}
                        </option>
                    }
                })
                .collect_view()
        }
    };
    let choose = |target: RwSignal<usize>| {
        move |event: leptos::ev::Event| {
            if let Ok(key) = event_target_value(&event).parse() {
                target.set(key);
            }
        }
    };
    let position = move |key: usize| {
        editor
            .jobs
            .with(|jobs| jobs.iter().position(|j| j.key == key).unwrap_or(0))
    };

    view! {
        <section aria-labelledby="input-title">
            <h2 id="input-title">"Instance"</h2>
            <label class="workers">
                "Workers"
                <input
                    type="number"
                    inputmode="numeric"
                    min="1"
                    max=limits.max_workers
                    prop:value=move || editor.workers.get()
                    on:input=move |e| editor.workers.set(event_target_value(&e))
                />
            </label>

            <h3>"Jobs"</h3>
            <div class="row head" aria-hidden="true">
                <span></span>
                <span>"Duration"</span>
                <span>"Due"</span>
                <span></span>
            </div>
            <For each=move || editor.jobs.get() key=|j| j.key let:job>
                <div class="row">
                    <span class="name">{move || job_name(position(job.key))}</span>
                    <input
                        type="number"
                        inputmode="numeric"
                        min="1"
                        max=limits.max_duration
                        aria-label=move || format!("{} duration", job_name(position(job.key)))
                        prop:value=move || job.duration.get()
                        on:input=move |e| job.duration.set(event_target_value(&e))
                    />
                    <input
                        type="number"
                        inputmode="numeric"
                        min="1"
                        max=limits.max_due
                        aria-label=move || format!("{} due time", job_name(position(job.key)))
                        prop:value=move || job.due.get()
                        on:input=move |e| job.due.set(event_target_value(&e))
                    />
                    <button
                        class="remove"
                        aria-label=move || format!("Remove {}", job_name(position(job.key)))
                        on:click=move |_| {
                            editor
                                .edges
                                .update(|edges| {
                                    edges
                                        .retain(|e| {
                                            e.before.get_untracked() != job.key
                                                && e.after.get_untracked() != job.key
                                        })
                                });
                            editor.jobs.update(|jobs| jobs.retain(|j| j.key != job.key));
                        }
                    >
                        "×"
                    </button>
                </div>
            </For>
            <button
                disabled=move || { editor.jobs.with(Vec::len) >= limits.max_jobs }
                on:click=move |_| {
                    let job = editor.job(3, 10);
                    editor.jobs.update(|jobs| jobs.push(job));
                }
            >
                "Add job"
            </button>

            <h3>"Precedence"</h3>
            <For each=move || editor.edges.get() key=|e| e.key let:edge>
                <div class="row edge">
                    <select aria-label="Before" on:change=choose(edge.before)>
                        {options(edge.before)}
                    </select>
                    <span>"→"</span>
                    <select aria-label="After" on:change=choose(edge.after)>
                        {options(edge.after)}
                    </select>
                    <button
                        class="remove"
                        aria-label="Remove precedence"
                        on:click=move |_| {
                            editor.edges.update(|edges| edges.retain(|e| e.key != edge.key))
                        }
                    >
                        "×"
                    </button>
                </div>
            </For>
            <div class="controls">
                <button
                    disabled=move || {
                        editor.jobs.with(Vec::len) < 2
                            || editor.edges.with(Vec::len) >= limits.max_precedences
                    }
                    on:click=move |_| {
                        let jobs = editor.jobs.get_untracked();
                        if let [.., before, after] = jobs[..] {
                            let edge = editor.edge(before.key, after.key);
                            editor.edges.update(|edges| edges.push(edge));
                        }
                    }
                >
                    "Add precedence"
                </button>
                <button on:click=move |_| editor.load_sample()>"Reset to sample"</button>
            </div>
        </section>
    }
}

#[component]
fn Metrics(frame: Memo<Option<Frame>>, run: Run) -> impl IntoView {
    let item = |name: String, value: String| {
        view! {
            <div>
                <dt>{name}</dt>
                <dd>{value}</dd>
            </div>
        }
    };
    move || {
        frame.get().map(|frame| {
            let step = format!("{} / {}", run.index.get() + 1, run.frames.with(Vec::len));
            view! {
                <dl class="metrics">
                    {item("Total lateness".into(), frame.objective.to_string())}
                    {item("Makespan".into(), frame.makespan.to_string())}
                    {frame.bound.map(|b| item("Lateness bound".into(), b.to_string()))}
                    {item("Step".into(), step)}
                    {item("Solver time".into(), format!("{} ms", frame.time_ms))}
                    {frame
                        .counters
                        .into_iter()
                        .map(|(name, value)| item(name.replace('_', " "), value.to_string()))
                        .collect_view()}
                </dl>
            }
        })
    }
}

#[component]
fn Table(instance: Instance, schedule: Memo<Option<scheduling_core::Schedule>>) -> impl IntoView {
    view! {
        <details>
            <summary>"Schedule table"</summary>
            <table>
                <thead>
                    <tr>
                        <th>"Job"</th>
                        <th>"Worker"</th>
                        <th>"Start"</th>
                        <th>"End"</th>
                        <th>"Due"</th>
                        <th>"Late by"</th>
                    </tr>
                </thead>
                <tbody>
                    {move || {
                        schedule
                            .get()
                            .map(|s| {
                                s.jobs
                                    .iter()
                                    .zip(&instance.jobs)
                                    .enumerate()
                                    .map(|(i, (s, job))| {
                                        let due = u64::from(job.due);
                                        view! {
                                            <tr class:late=(s.end > due)>
                                                <td>{job_name(i)}</td>
                                                <td>{s.worker + 1}</td>
                                                <td>{s.start}</td>
                                                <td>{s.end}</td>
                                                <td>{due}</td>
                                                <td>{s.end.saturating_sub(due)}</td>
                                            </tr>
                                        }
                                    })
                                    .collect_view()
                            })
                    }}
                </tbody>
            </table>
        </details>
    }
}
