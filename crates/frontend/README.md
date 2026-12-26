# scheduling-frontend

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --version 0.22.3 --locked
cd crates/frontend && trunk serve --open
```

Set `SCHEDULING_API_URL` at build time to use a real API. GitHub Pages reads it
from the repository variable of the same name. In the repository settings, the
Pages source must be "GitHub Actions".

Limits and difficulty come from [`data/limits.json`](../../data/limits.json),
built into the app.

## Still mocked

| What                      | Where                      | Replace with                        |
|---------------------------|----------------------------|-------------------------------------|
| Annealing and GRASP       | `src/mock.rs`              | `scheduling-solvers`                |
| HiGHS without an API URL  | `src/mock.rs`              | `scheduling-api`                    |

## Contracts assumed

- API: `POST {SCHEDULING_API_URL}/solve` with an `Instance` as JSON returns
  `{ "status": SolveStatus, "frames": [Frame] }`, with CORS allowing the Pages
  origin. See [`crates/api`](../api/README.md).

Pumpkin is not mocked: it is `scheduling-cp`, run in the Web Worker with a 5
second limit. Its frames arrive together when it stops.

Every frame received is decoded again and rejected if its objective does not match.
