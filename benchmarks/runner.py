"""Runs one solver process and measures it."""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BINARY = os.environ.get("SOLVE_BIN", str(ROOT / "target/release/examples/solve"))
PUMPKIN = os.environ.get("PUMPKIN_BIN", str(ROOT / "target/release/examples/pumpkin"))
HEURISTICS = ("annealing", "grasp")
EXACT = ("highs", "pumpkin")


def command(solver, path, seed, limit):
    if solver == "pumpkin":
        return [PUMPKIN, str(path), str(seed), str(int(limit * 1000))]
    return [BINARY, solver, str(path), str(seed), str(int(limit * 1000))]


def verify(text):
    """Core's judgement of a run; returns an error message or None."""
    with tempfile.NamedTemporaryFile("w", suffix=".json") as file:
        file.write(text)
        file.flush()
        done = subprocess.run([BINARY, "verify", file.name], capture_output=True, text=True)
    return None if done.returncode == 0 else done.stderr.strip()


def summarize(frames):
    if not frames:
        return {"status": "no_solution"}
    first, last = frames[0], frames[-1]
    return {
        "status": "ok",
        "first_ms": first["time_ms"],
        "best_ms": last["counters"]["best_ms"],
        "end_ms": last["time_ms"],
        "objective": (last["objective"], last["makespan"]),
        "first_objective": (first["objective"], first["makespan"]),
        "bound": last["bound"],
        "proven_optimal": bool(last["counters"]["proven_optimal"]),
        "frames": len(frames),
    }


def run(solver, path, seed, limit):
    """Peak memory is the whole process's, including its runtime and libraries."""
    with tempfile.TemporaryFile("w+") as out, tempfile.TemporaryFile("w+") as err:
        process = subprocess.Popen(command(solver, path, seed, limit), stdout=out, stderr=err)
        # Model building and presolve can overrun a solver's own limit.
        deadline = max(4 * limit, limit + 10)
        killer = subprocess.Popen(["sh", "-c", f"sleep {deadline} && kill -9 {process.pid}"],
                                  start_new_session=True)
        _, status, usage = os.wait4(process.pid, 0)
        os.killpg(killer.pid, 9)
        killer.wait()
        process.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        err.seek(0)
        text = out.read()
        # ru_maxrss is in bytes on macOS and in kilobytes on Linux.
        memory = usage.ru_maxrss / (1 << 20 if sys.platform == "darwin" else 1 << 10)
        if process.returncode != 0:
            status = "killed" if process.returncode == -9 else "error"
            return {"status": status, "memory_mb": memory, "message": err.read()[-500:]}
    error = verify(text)
    if error:
        return {"status": "invalid", "memory_mb": memory, "message": error}
    return summarize(json.loads(text)["frames"]) | {"memory_mb": round(memory, 1)}
