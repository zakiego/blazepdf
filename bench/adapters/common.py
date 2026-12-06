"""Shared harness glue for the Python adapters. Copied from github.com/zakiego/pdf-bench (MIT); see its bench/PROTOCOL.md.

Each adapter defines a dict of task functions and calls run(TASKS, version).
A task function takes (inputs, output) and returns {"pages": int, "text": str?}.
"""

from __future__ import annotations

import json
import sys
import time
import traceback
from typing import Callable

MAX_ITER = 20


def run(tasks: dict[str, Callable], version: str) -> None:
    task, budget_ms, output, *inputs = sys.argv[1:]
    budget = float(budget_ms)
    if task not in tasks:
        print(json.dumps({"error": f"unsupported task {task}"}))
        sys.exit(3)
    fn = tasks[task]
    try:
        t0 = time.perf_counter()
        result = fn(inputs, output)
        first = (time.perf_counter() - t0) * 1000
        times: list[float] = []
        min_iter = 1 if first * 3 > budget else 3
        while len(times) < MAX_ITER and (len(times) < min_iter or sum(times) < budget):
            t0 = time.perf_counter()
            result = fn(inputs, output)
            times.append((time.perf_counter() - t0) * 1000)
    except Exception as e:  # noqa: BLE001
        traceback.print_exc(file=sys.stderr)
        print(json.dumps({"error": f"{type(e).__name__}: {e}"[:500], "version": version}))
        sys.exit(1)
    text = result.get("text")
    if task == "extract" and text is not None:
        with open(output, "w", encoding="utf-8", errors="surrogatepass") as f:
            f.write(text)
    print(
        json.dumps(
            {
                "first_ms": first,
                "times_ms": times,
                "pages": result.get("pages"),
                "chars": len(text) if text is not None else None,
                "version": version,
            }
        )
    )
