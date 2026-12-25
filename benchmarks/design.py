"""The experiment: which instances, which budgets."""

import json
from pathlib import Path

from generate import instance

SEEDS = (0, 1, 2)
EXACT_LIMIT = 5.0
HEURISTIC_LIMIT = 1.0
HEURISTIC_SEEDS = (0, 1, 2)

BASE = dict(workers=3, density=1.0, tightness=0.8)

# Jobs against due-time tightness, then one factor at a time around 30 jobs.
CELLS = [
    BASE | {"jobs": jobs, "tightness": tightness}
    for jobs in (8, 15, 30, 60, 120)
    for tightness in (0.2, 0.8)
] + [
    BASE | {"jobs": 30} | change
    for change in ({"tightness": 0.5}, {"workers": 2}, {"workers": 6}, {"density": 0.0}, {"density": 3.0})
] + [BASE | {"jobs": 240}]


def instances():
    for cell in CELLS:
        for seed in SEEDS:
            name = "n{jobs}-m{workers}-d{density:g}-t{tightness:g}".format(**cell) + f"-s{seed}"
            yield name, cell | {"seed": seed}, instance(seed=seed, **cell)


if __name__ == "__main__":
    # The exact instances of the campaign, for analyze.py and for reruns.
    out = Path(__file__).parent / "instances.jsonl"
    out.write_text("".join(json.dumps({"name": name} | data) + "\n" for name, _, data in instances()))
