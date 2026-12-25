# benchmarks

Results and their limits are in [report.md](report.md); per-instance-shape
tables in [results/summary.md](results/summary.md).

Run from the repository root. The whole campaign takes about 25 minutes.

```sh
uv venv -p 3.13 .venv && uv pip install -p .venv playwright
cargo install wasm-bindgen-cli --version 0.2.131 --locked
cargo build --release -p scheduling-solvers --features highs --example solve
cargo build --release -p scheduling-solvers --example wasm --target wasm32-unknown-unknown
cargo build --release -p scheduling-cp --example pumpkin
cargo build --release -p scheduling-cp --example pumpkin_wasm --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir target/pumpkin-web \
    target/wasm32-unknown-unknown/release/examples/pumpkin_wasm.wasm

# All solvers must agree on small instances.
.venv/bin/python benchmarks/crosscheck.py

# 1 vCPU, about 20 minutes. Appends, so remove the old results first.
rm benchmarks/results/*.jsonl
docker build -f benchmarks/Dockerfile -t scheduling-bench .
docker run --rm --cpus=1 --memory=4g -v "$PWD/benchmarks:/work/benchmarks" scheduling-bench \
    python benchmarks/campaign.py annealing grasp highs pumpkin --env docker-1cpu

# Browser (needs Google Chrome), about 8 minutes. Appends too.
.venv/bin/python benchmarks/browser.py annealing grasp pumpkin

python3 benchmarks/design.py    # writes instances.jsonl
python3 benchmarks/analyze.py   # writes results/summary.md and data/limits.json
```
