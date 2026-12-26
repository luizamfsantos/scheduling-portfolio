"""All solvers must agree on small instances.

Every run is verified with core. Exact solvers must prove the same optimum, and
heuristics must never beat it. Exits non-zero on any disagreement.
"""

import argparse
import json
import random
import sys
import tempfile
from pathlib import Path

from generate import instance
from runner import EXACT, HEURISTICS, run

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--instances", type=int, default=60)
parser.add_argument("--solvers", nargs="+", default=list(HEURISTICS + EXACT))
args = parser.parse_args()

rng = random.Random(0)
failures, misses, unproven = [], {s: 0 for s in args.solvers}, 0
with tempfile.TemporaryDirectory() as directory:
    path = Path(directory) / "instance.json"
    for i in range(args.instances):
        shape = dict(jobs=rng.randint(4, 12), workers=rng.randint(1, 4),
                     density=rng.choice([0, 0.5, 1.5]), tightness=rng.choice([0.2, 0.5, 0.9, 1.0]), seed=i)
        path.write_text(json.dumps(instance(**shape)))
        results = {s: run(s, path, seed=i, limit=2.0 if s in HEURISTICS else 60.0) for s in args.solvers}
        for solver, result in results.items():
            if result["status"] != "ok":
                failures.append(f"{shape} {solver}: {result['status']}")
        optima = {s: r["objective"] for s, r in results.items() if s in EXACT and r.get("proven_optimal")}
        unproven += sum(s in EXACT for s in args.solvers) - len(optima)
        if len(set(optima.values())) > 1:
            failures.append(f"{shape}: exact solvers disagree {optima}")
        if not optima:
            continue
        optimum = min(optima.values())
        for solver, result in results.items():
            if result["status"] != "ok":
                continue
            if result["objective"] < optimum or result["bound"] > optimum[0]:
                failures.append(f"{shape} {solver}: {result['objective']} bound {result['bound']}, optimum {optimum}")
            misses[solver] += result["objective"] != optimum

print(f"{args.instances} instances, {unproven} exact runs without proof")
print("missed the optimum:", misses)
print("\n".join(failures) or "no disagreements")
sys.exit(1 if failures else 0)
