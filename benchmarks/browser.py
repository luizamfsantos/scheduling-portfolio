"""Runs the in-browser solvers as WASM in headless Google Chrome.

    python benchmarks/browser.py annealing grasp pumpkin


Memory is the size of the module's linear memory after solving, which is its
peak. It excludes the JavaScript heap and the browser itself. Each run uses a
fresh instance of the module. Appends to results/browser.jsonl.
"""

import argparse
import base64
import json
import time
from pathlib import Path

from playwright.sync_api import sync_playwright

from design import EXACT_LIMIT, HEURISTIC_LIMIT, HEURISTIC_SEEDS, instances
from runner import HEURISTICS, ROOT, summarize, verify

WASM = ROOT / "target/wasm32-unknown-unknown/release/examples/wasm.wasm"
# Output of wasm-bindgen, served to the page from a made-up origin.
PUMPKIN = ROOT / "target/pumpkin-web"
ORIGIN = "http://pumpkin.invalid/"

SOLVE = """async ([instance, solver, seed, limit]) => {
  let wasm;
  const module = await WebAssembly.instantiate(window.module, { env: { now: () => performance.now() } });
  wasm = module.exports;
  const input = new TextEncoder().encode(instance);
  const address = wasm.alloc(input.length);
  new Uint8Array(wasm.memory.buffer, address, input.length).set(input);
  const output = wasm.solve(solver, seed, limit);
  const frames = new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, output, wasm.output_len()));
  return [frames, wasm.memory.buffer.byteLength];
}"""

SOLVE_PUMPKIN = """async ([instance, seed, limit]) => {
  const module = await import('%spumpkin_wasm.js');
  const wasm = await module.default();
  return [module.solve(instance, seed, limit), wasm.memory.buffer.byteLength];
}""" % ORIGIN


def serve(route):
    name = route.request.url.removeprefix(ORIGIN)
    if not name:
        return route.fulfill(body="<html></html>", content_type="text/html")
    kind = "application/wasm" if name.endswith(".wasm") else "text/javascript"
    route.fulfill(body=(PUMPKIN / name).read_bytes(), content_type=kind)


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("solvers", nargs="+", choices=HEURISTICS + ("pumpkin",))
args = parser.parse_args()

results = Path(__file__).parent / "results" / "browser.jsonl"
results.parent.mkdir(exist_ok=True)
started = time.time()
with sync_playwright() as playwright, results.open("a") as out:
    browser = playwright.chromium.launch(channel="chrome")
    page = browser.new_page()
    page.route(ORIGIN + "**", serve)
    compiled = base64.b64encode(WASM.read_bytes()).decode()
    version = browser.version
    for name, shape, data in instances():
        text = json.dumps(data)
        for solver in args.solvers:
            heuristic = solver in HEURISTICS
            limit = HEURISTIC_LIMIT if heuristic else EXACT_LIMIT
            for seed in HEURISTIC_SEEDS if heuristic else (0,):
                # A new page, so that memory is this run's alone.
                page.goto(ORIGIN)
                if heuristic:
                    page.evaluate(
                        "async (b64) => { window.module = await WebAssembly.compile("
                        "Uint8Array.from(atob(b64), c => c.charCodeAt(0))); }", compiled)
                    index = HEURISTICS.index(solver)
                    frames, memory = page.evaluate(SOLVE, [text, index, seed, int(limit * 1000)])
                else:
                    frames, memory = page.evaluate(SOLVE_PUMPKIN, [text, seed, int(limit * 1000)])
                frames = json.loads(frames)
                error = verify(json.dumps({"mock": False, "instance": data, "frames": frames}))
                row = dict(env="browser", browser=f"Chrome {version}", instance=name, **shape,
                           solver=solver, limit_s=limit,
                           precedences=len(data["precedences"]), memory_mb=memory / (1 << 20))
                row["instance_seed"], row["seed"] = shape["seed"], seed
                row |= {"status": "invalid", "message": error} if error else summarize(frames)
                out.write(json.dumps(row) + "\n")
                out.flush()
        print(f"{name} {time.time() - started:.0f}s", flush=True)
    browser.close()
