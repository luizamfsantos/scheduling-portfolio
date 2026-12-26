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
built into the app. The `browser_max_*` limits bound the editor; the other
`max_*` limits are the server's, and HiGHS is disabled beyond them.

## Solvers

Annealing and GRASP (`scheduling-solvers`, 1 second) and Pumpkin
(`scheduling-cp`, 5 seconds) run in the Web Worker. Their frames arrive together
when they stop. HiGHS runs in the API and is unavailable without its URL.

## Contracts assumed

- API: `POST {SCHEDULING_API_URL}/solve` with an `Instance` as JSON returns
  `{ "status": SolveStatus, "frames": [Frame] }`, with CORS allowing the Pages
  origin. See [`crates/api`](../api/README.md).

Every frame received is decoded again and rejected if its objective does not match.
