# scheduling-frontend

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --version 0.22.3 --locked
cd crates/frontend && trunk serve --open
```

Set `SCHEDULING_API_URL` at build time to use a real API. GitHub Pages reads it
from the repository variable of the same name. In the repository settings, the
Pages source must be "GitHub Actions".

## Still mocked

| What                      | Where                      | Replace with                        |
|---------------------------|----------------------------|-------------------------------------|
| Limits and difficulty     | `assets/mock/limits.json`  | `data/limits.json`                  |
| Annealing and GRASP       | `src/mock.rs`              | `scheduling-solvers`                |
| HiGHS without an API URL  | `src/mock.rs`              | `scheduling-api`                    |
| CP-SAT and Gurobi runs    | `assets/mock/precomputed/` | output of `precompute/`, `mock` off |

## Contracts assumed

- API: `POST {SCHEDULING_API_URL}/solve/highs` with an `Instance` as JSON returns
  `{ "frames": [Frame] }`, with CORS allowing the Pages origin.
- Saved run: `{ "mock": bool, "instance": Instance, "frames": [Frame] }`.

Every frame received is decoded again and rejected if its objective does not match.
