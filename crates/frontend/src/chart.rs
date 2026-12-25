//! The animated SVG Gantt chart.

use leptos::html;
use leptos::prelude::*;
use scheduling_core::{Instance, Schedule};
use scheduling_frontend::checks::job_name;
use scheduling_frontend::gantt::{Block, blocks, interpolate, waits};

const GUTTER: f64 = 34.0;
const AXIS: f64 = 24.0;
const ROW: f64 = 52.0;
const BLOCK: f64 = 30.0;
/// Space above the blocks in a row, used by arrows between neighbours.
const TOP: f64 = 16.0;
/// Narrowest time unit; longer schedules scroll sideways.
const MIN_UNIT: f64 = 14.0;
const TWEEN_MS: f64 = 900.0;

pub fn reduced_motion() -> bool {
    window()
        .match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten()
        .is_some_and(|query| query.matches())
}

/// Moves `shown` towards `target` one animation frame at a time.
fn tween(
    generation: StoredValue<u64>,
    run: u64,
    started: f64,
    from: Vec<Block>,
    target: Vec<Block>,
    shown: RwSignal<Vec<Block>>,
    progress: RwSignal<f64>,
) {
    request_animation_frame(move || {
        // `None` once the chart is gone; a newer value once superseded.
        if generation.try_get_value() != Some(run) {
            return;
        }
        let t = ((js_sys::Date::now() - started) / TWEEN_MS).min(1.0);
        shown.set(interpolate(&from, &target, t));
        progress.set(t);
        if t < 1.0 {
            tween(generation, run, started, from, target, shown, progress);
        }
    });
}

#[component]
pub fn Chart(
    instance: Instance,
    #[prop(into)] schedule: Signal<Option<Schedule>>,
    /// Longest makespan of the run, so the time scale stays still.
    #[prop(into)]
    span: Signal<u64>,
) -> impl IntoView {
    let shown = RwSignal::new(Vec::<Block>::new());
    let progress = RwSignal::new(1.0);
    let generation = StoredValue::new(0u64);
    Effect::new(move |_| {
        let Some(schedule) = schedule.get() else {
            shown.set(Vec::new());
            return;
        };
        let target = blocks(&schedule);
        let from = shown.get_untracked();
        generation.update_value(|g| *g += 1);
        if from.is_empty() || reduced_motion() {
            shown.set(target);
            progress.set(1.0);
        } else {
            progress.set(0.0);
            let run = generation.get_value();
            tween(
                generation,
                run,
                js_sys::Date::now(),
                from,
                target,
                shown,
                progress,
            );
        }
    });

    let scroller = NodeRef::<html::Div>::new();
    let available = RwSignal::new(320.0);
    let measure = move || {
        if let Some(element) = scroller.get_untracked() {
            available.set(f64::from(element.client_width()));
        }
    };
    Effect::new(move |_| {
        if scroller.get().is_some() {
            measure();
        }
    });
    let resize = window_event_listener(leptos::ev::resize, move |_| measure());
    on_cleanup(move || resize.remove());

    let unit = Memo::new(move |_| {
        ((available.get() - GUTTER - 8.0) / span.get().max(1) as f64).max(MIN_UNIT)
    });
    let x = move |time: f64| GUTTER + time * unit.get();
    let top = |row: f64| AXIS + row * ROW + TOP;
    let width = move || x(span.get().max(1) as f64) + 8.0;
    let height = AXIS + instance.workers as f64 * ROW;

    let ticks = move || {
        let span = span.get().max(1);
        // Round steps at least 32px apart.
        let step = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 5000]
            .into_iter()
            .find(|&s| s as f64 * unit.get() >= 32.0)
            .unwrap_or(10_000);
        (0..=span)
            .step_by(step as usize)
            .map(|t| {
                view! {
                    <line class="tick" x1=x(t as f64) x2=x(t as f64) y1=AXIS y2=height />
                    <text class="tick-label" x=x(t as f64) y="15">
                        {t}
                    </text>
                }
            })
            .collect_view()
    };

    let rows = (0..instance.workers)
        .map(|w| {
            view! {
                <text class="row-label" x="4" y=top(w as f64) + BLOCK / 2.0>
                    {format!("W{}", w + 1)}
                </text>
            }
        })
        .collect_view();

    let waiting = {
        let instance = instance.clone();
        move || {
            schedule.get().map(|schedule| {
                waits(&instance, &schedule)
                    .into_iter()
                    .map(|wait| {
                        view! {
                            <rect
                                class="wait"
                                x=x(wait.start as f64)
                                y=top(wait.worker as f64)
                                width=(wait.end - wait.start) as f64 * unit.get()
                                height=BLOCK
                                opacity=move || progress.get()
                            >
                                <title>{format!("Waiting {} to {}", wait.start, wait.end)}</title>
                            </rect>
                        }
                    })
                    .collect_view()
            })
        }
    };

    let jobs = (0..instance.jobs.len())
        .map(|job| {
            let due = u64::from(instance.jobs[job].due);
            let block = Memo::new(move |_| shown.with(|s| s.get(job).copied()));
            let scheduled = Memo::new(move |_| schedule.with(|s| s.as_ref().map(|s| s.jobs[job])));
            let late = move || scheduled.get().is_some_and(|s| s.end > due);
            move || {
                block.get().map(|b| {
                    let w = (b.length * unit.get() - 2.0).max(2.0);
                    let title = scheduled.get().map(|s| {
                        format!(
                            "{}: {} to {}, due {due}{}",
                            job_name(job),
                            s.start,
                            s.end,
                            if s.end > due { " (late)" } else { "" },
                        )
                    });
                    view! {
                        <g class="job" class:late=late>
                            <title>{title}</title>
                            <rect x=x(b.start) + 1.0 y=top(b.row) width=w height=BLOCK rx="4" />
                            <text x=x(b.start) + 1.0 + w / 2.0 y=top(b.row) + BLOCK / 2.0>
                                {job_name(job)}
                            </text>
                        </g>
                    }
                })
            }
        })
        .collect_view();

    let arrows = instance
        .precedences
        .iter()
        .map(|p| {
            let (before, after) = (p.before, p.after);
            let path = move || {
                shown.with(|s| {
                    let (Some(a), Some(b)) = (s.get(before), s.get(after)) else {
                        return String::new();
                    };
                    let inset = 5.0;
                    let x1 = (x(a.start + a.length) - inset).max(x(a.start));
                    let x2 = x(b.start) + inset;
                    if (a.row - b.row).abs() < 0.05 {
                        // Arc over the top of the row.
                        let y = top(a.row);
                        let lift = y - TOP + 2.0;
                        format!("M{x1},{y} C{x1},{lift} {x2},{lift} {x2},{y}")
                    } else {
                        let down = b.row > a.row;
                        let y1 = top(a.row) + if down { BLOCK } else { 0.0 };
                        let y2 = top(b.row) + if down { 0.0 } else { BLOCK };
                        let mid = (y1 + y2) / 2.0;
                        format!("M{x1},{y1} C{x1},{mid} {x2},{mid} {x2},{y2}")
                    }
                })
            };
            view! { <path class="arrow" d=path marker-end="url(#head)" /> }
        })
        .collect_view();

    view! {
        <div class="chart" node_ref=scroller>
            <svg
                width=width
                height=height
                role="img"
                aria-label="Gantt chart of the current schedule. The same data is in the table below."
            >
                <defs>
                    <pattern
                        id="hatch"
                        width="6"
                        height="6"
                        patternUnits="userSpaceOnUse"
                        patternTransform="rotate(45)"
                    >
                        <line class="hatch-line" x1="0" y1="0" x2="0" y2="6" />
                    </pattern>
                    <marker
                        id="head"
                        viewBox="0 0 8 8"
                        refX="7"
                        refY="4"
                        markerWidth="7"
                        markerHeight="7"
                        orient="auto"
                    >
                        <path class="arrow-head" d="M0,0 L8,4 L0,8 z" />
                    </marker>
                </defs>
                {ticks}
                {rows}
                {waiting}
                {jobs}
                {arrows}
            </svg>
        </div>
    }
}
