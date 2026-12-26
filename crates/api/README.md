# scheduling-api

Solves instances with HiGHS.

## Run locally

Building HiGHS needs CMake, a C++ compiler and libclang (macOS:
`xcode-select --install && brew install cmake`; Debian: `apt install cmake
g++ libclang-dev`). The first build takes a few minutes.

From the repository root:

```sh
PORT=8081 ALLOWED_ORIGIN=http://127.0.0.1:8080 cargo run --release -p scheduling-api
curl -s localhost:8081/solve -H 'content-type: application/json' -d @data/sample.json
```

With the frontend, in a second terminal (`trunk serve` uses port 8080; open it
as `127.0.0.1`, not `localhost`, to match the origin):

```sh
cd crates/frontend
SCHEDULING_API_URL=http://127.0.0.1:8081 trunk serve --open
```

With Docker:

```sh
docker build -f crates/api/Dockerfile -t scheduling-api .
docker run --rm -p 8081:8080 -e ALLOWED_ORIGIN=http://127.0.0.1:8080 scheduling-api
```

## Configuration

| Variable | Default | Meaning |
|---|---|---|
| `PORT` | `8080` | Set by Cloud Run |
| `ALLOWED_ORIGIN` | none | The one origin allowed by CORS, such as `https://<user>.github.io` (no path) |
| `SOLVE_TIME_LIMIT_MS` | `5000` | HiGHS time limit, at most 20000 |
| `MAX_CONCURRENT_SOLVES` | `1` | Solves at once; more are refused with 429 |

CORS only restricts browsers. It is not access control.

## Endpoints

| Request | Response |
|---|---|
| `GET /health` | `ok` |
| `GET /limits` | [`data/limits.json`](../../data/limits.json) |
| `POST /validate` with an instance | `{ "valid": bool, "errors": [string] }` |
| `POST /solve` with an instance | `{ "status": string, "frames": [Frame] }` |

An instance is core's `Instance`, sent as `application/json`; job ids are indices
into `jobs`:

```json
{ "workers": 2,
  "jobs": [{ "duration": 3, "due": 5 }, { "duration": 2, "due": 4 }],
  "precedences": [{ "before": 0, "after": 1 }] }
```

| Status | Meaning | Frames |
|---|---|---|
| `optimal` | the last frame is proven optimal | 1 to 10 |
| `feasible` | the time limit ended the search | 1 to 10 |
| `infeasible` | the precedences form a cycle | none |
| `unknown` | no schedule found in time | none |

Frames arrive together when the solve ends.

## Limits

- Size: at least one job, and the maxima in `data/limits.json` (built into the
  binary). Over them: 422.
- Body: 64 KiB, else 413.
- Time: HiGHS gets `SOLVE_TIME_LIMIT_MS` but can overrun it. After twice that
  plus 10 s (at most 25 s) the answer is `unknown`. The abandoned solve keeps its
  slot until it returns. A request not finished 3 s later gets 408.

Errors are `{ "error": string }` (the 408 has no body): 400 or 415 for a bad
body, 422 for an invalid instance, 429 when busy, 500 if the solver fails.
