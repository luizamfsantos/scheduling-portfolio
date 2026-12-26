# Solver limits, measured 2026-12-25

720 runs on 48 instances: 16 shapes (jobs, workers, precedence density, due time
tightness) with 3 seeds each. Full tables are in
[results/summary.md](results/summary.md), the limits in
[`data/limits.json`](../data/limits.json).

## Setup

| Solver | Environment | Time limit | Seeds per instance |
|---|---|---|---|
| Annealing, GRASP | WASM, Chrome 159; 1 vCPU | 1 s | 3 |
| Pumpkin 0.5 (CP) | WASM, Chrome 159; 1 vCPU | 5 s | 1 |
| HiGHS 1.16 | 1 vCPU | 5 s | 1 |

"1 vCPU" is a Linux arm64 container on an Apple M1 Pro with `--cpus=1
--memory=4g`. Every frame of every run was decoded by `scheduling-core`. No
proven optimum was contradicted by another run.

## Tiers

| Tier | Shapes measured (3 workers, density 1 unless said) |
|---|---|
| easy | 8 and 15 jobs; 30 jobs at density 3 |
| medium | 30 jobs at tightness 0.5, or with 6 workers |
| hard | 30 jobs otherwise; 60 and 120 jobs |
| blocked | 240 jobs: HiGHS found no schedule |

- **easy:** both exact solvers (HiGHS, Pumpkin) proved the optimum, and every
  heuristic run reached it.
- **medium:** the optimum is known and each heuristic reached it in at least 2/3 of runs.
- **hard:** every solver returned a schedule, but the above does not hold.
- **blocked:** some solver returned none.

## Findings

- **Heuristics are fast and small.** In the browser the first schedule took at most
  1 ms and WASM memory stayed under 1.3 MB.
- **They reached the known optimum** in 84/84 runs (annealing) and 82/84 (GRASP)
  in the browser. Optima are known for only 28 of 48 instances, the easier ones.
- **Annealing beats GRASP on large instances.** At 120 jobs it had the lower
  objective in 18 of 18 paired runs on 1 vCPU. At 30 jobs they tied in 62 of 63.
- **Pumpkin suits small instances.** It proved 19 of 48 within 5 s and reached the
  known optimum in 22 of 28. From 60 jobs its median tardiness was hundreds to
  thousands above the best schedule found. It used up to 72 MB in the browser.
- **HiGHS proves the most** (27 of 48) but needs memory and overruns its limit.
  Peak memory was 380 MB at 120 jobs and 824 MB at 240, where it found nothing.
  Some runs took almost 9 s against a 5 s limit. A 512 MB server would be tight
  at 120 jobs.

## Pumpkin's first schedule

Pumpkin's default search sometimes spent the whole limit without finding any
schedule, depending on the seed. `scheduling-cp` therefore first lets it start the
earliest job first, which needs no backtracking, and seeds the default search
with that schedule. Its `first_ms` is the time of that construction.

## Reading the limits

- `max_duration` is 10 and `max_due` 276 because nothing larger was tested. Exact
  models grow with total work, so longer jobs are likely much harder.
- `max_jobs` is 90. Every solver answered at 120 jobs on the benchmark machine,
  but HiGHS mostly did not on Cloud Run (below). The limit applies to all
  solvers, although the others handle more.
- The `browser_max_*` limits bound the demo's editor: 240 jobs, the largest size
  every in-browser solver answered. The other `max_*` limits are the server's.
- The demo labels an instance with the tier of the nearest measured shape, among
  those of the smallest measured size that is at least as large.

## On Cloud Run, measured 2026-12-26

The deployed API (1 vCPU, 1 GiB, us-central1) on instances from `generate.py`:
3 workers, density 1, tightness 0.2 and 0.8, seeds 0 to 2, one run each. "First"
is the time to the first schedule.

| Jobs | HiGHS limit | Got a schedule | First |
|---|---|---|---|
| 30 | 5 s | 6/6 | not recorded |
| 60 | 5 s | 6/6 | not recorded |
| 75 | 10 s | 6/6 | 4.6 to 6.8 s |
| 90 | 10 s | 6/6 | 6.9 to 9.2 s |
| 105 | 10 s | 6/6, some after overrunning | 9.0 to 12.6 s |
| 120 | 5 s | 0/6 | – |
| 120 | 10 s | 0/6 | – |

With the second-generation execution environment and 10 s, 6/6 answered at 90
jobs (7.5 to 8.5 s), 4/6 at 105 and 1/6 at 120, so it was not kept. The API now
runs with a 10 s limit.

## Not measured

- **Server behavior beyond the table above.** No cold start or concurrent
  requests, and no other worker counts or densities on Cloud Run.
- **Other browsers and devices.** Only desktop Chrome, headless, on the main thread
  rather than in a Web Worker. No Firefox, Safari or phones.
- **Longer time limits.** The frontend waits 30 s for HiGHS; it got 5 s here. More
  would probably move some shapes to an easier tier.
- **The heuristics' default evaluation budget** (200,000). Runs were limited by time.
- **Timing noise.** One run per instance and seed. Times have 1 ms resolution.
- **Other Pumpkin seeds and search strategies** on the full set.
- **Longer durations, more than 6 workers, factor interactions.** Workers and
  density were varied one at a time, at 30 jobs only.
- **Full memory use.** Browser numbers are WASM linear memory only. Native numbers
  are peak process memory, and nothing below about 13 MB can be seen for the Rust
  binaries: the measurement includes the launching process.
- **Optimality gap** for the 20 instances without a known optimum.

## Notes on the data

- Runs with a single incumbent first recorded it only at the end of the run. The
  recorders are fixed, and `first_ms` was set to `best_ms` in the affected rows,
  which is the same moment. Those batches were not rerun.
- The annealing, GRASP and HiGHS batches were measured first; the Mac slept for 33
  seconds during the smallest instances of the 1 vCPU batch. The Pumpkin batches
  were run separately, later the same day, with sleep prevented.
