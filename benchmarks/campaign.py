"""Runs native solvers over the design and appends one JSON row per run.

The measurements use a container limited to one CPU, see README.md.
"""

import argparse
import json
import tempfile
import time
from pathlib import Path

from design import EXACT_LIMIT, HEURISTIC_LIMIT, HEURISTIC_SEEDS, instances
from runner import HEURISTICS, run

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("solvers", nargs="+")
parser.add_argument("--env", required=True, help="label stored with each row")
args = parser.parse_args()

results = Path(__file__).parent / "results" / f"{args.env}.jsonl"
results.parent.mkdir(exist_ok=True)
started = time.time()
with tempfile.TemporaryDirectory() as directory, results.open("a") as out:
    path = Path(directory) / "instance.json"
    for name, shape, data in instances():
        path.write_text(json.dumps(data))
        for solver in args.solvers:
            heuristic = solver in HEURISTICS
            limit = HEURISTIC_LIMIT if heuristic else EXACT_LIMIT
            for seed in HEURISTIC_SEEDS if heuristic else (0,):
                row = dict(env=args.env, instance=name, **shape, solver=solver, solver_seed=seed,
                           limit_s=limit, precedences=len(data["precedences"]))
                row["instance_seed"], row["seed"] = shape["seed"], seed
                out.write(json.dumps(row | run(solver, path, seed, limit)) + "\n")
                out.flush()
        print(f"{name} {time.time() - started:.0f}s", flush=True)
