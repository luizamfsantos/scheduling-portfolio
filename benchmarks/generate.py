"""Reproducible random instances.

- density: mean number of direct predecessors per job.
- tightness, 0 to 1: a job's due time is its earliest finish (its longest chain
  of predecessors) plus a random slack of up to (1 - tightness) times twice the
  work per worker.
"""

import random


def instance(jobs, workers, density, tightness, seed):
    rng = random.Random(f"{jobs}/{workers}/{density}/{tightness}/{seed}")
    duration = [rng.randint(1, 10) for _ in range(jobs)]
    # Each of the jobs*(jobs-1)/2 ordered pairs is an edge with this probability.
    probability = min(1.0, 2 * density / max(jobs - 1, 1))
    edges = [(a, b) for b in range(jobs) for a in range(b) if rng.random() < probability]
    finish = list(duration)
    for a, b in edges:  # sorted by b, and a < b
        finish[b] = max(finish[b], finish[a] + duration[b])
    spread = (1 - tightness) * 2 * sum(duration) / workers
    return {
        "workers": workers,
        "jobs": [{"duration": p, "due": f + int(rng.random() * spread)} for p, f in zip(duration, finish)],
        "precedences": [{"before": a, "after": b} for a, b in edges],
    }
