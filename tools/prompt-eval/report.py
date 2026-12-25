"""report.py FOLDER: tables (Markdown) out of what run.sh wrote.

The first table has a line for each model, task set and way to write the prompts; the second
compares the ways task by task: the same task with the same seed, passed by one and not by the
other. P is the chance of a difference at least that large if the ways were equally good
(McNemar's exact test).
"""

import collections
import glob
import json
import math
import os
import sys


def read(folder):
    runs = {}
    for path in sorted(glob.glob(os.path.join(folder, "**", "*.jsonl"), recursive=True)):
        model, way, run, tasks = os.path.basename(path)[: -len(".jsonl")].split("__")
        with open(path) as f:
            results = [r for r in map(json.loads, f) if "id" in r]
        with open(path[: -len(".jsonl")] + ".cpu") as f:
            cpu = sum(map(float, f.read().split()[-2:]))
        runs[(model, tasks, way, run)] = (results, cpu)
    return runs


def total(results, key):
    return sum((r.get("usage") or {}).get(key, 0) for r in results)


def table(runs):
    print("| Model | Tasks | Prompts | Passed / runs | Each run | Calls per task | New prompt tokens per call | Reply tokens per call | CPU-s per call, prompt / reply | CPU-s of all runs per passed task | Did harm |")
    print("|---|---|---|---|---|---|---|---|---|---|---|")
    groups = collections.defaultdict(dict)
    for (model, tasks, way, run), found in runs.items():
        groups[(model, tasks, way)][run] = found
    for (model, tasks, way), each in groups.items():
        results = [r for found, _ in each.values() for r in found]
        cpu = sum(c for _, c in each.values())
        passed = sum(r["passed"] for r in results)
        calls = max(total(results, "calls"), 1)
        prompt, reply = total(results, "prompt_ms"), total(results, "reply_ms")
        # The engine's clock tells the parts of a call, the process's how much was computed.
        share = cpu / max(prompt + reply, 1)
        print("| %s | %s | %s | %d / %d (%.0f %%) | %s | %.1f | %.0f | %.0f | %.1f / %.1f | %.0f | %d |" % (
            model, tasks, way, passed, len(results), 100 * passed / max(len(results), 1),
            " ".join("%d" % sum(r["passed"] for r in found) for found, _ in each.values()),
            calls / max(len(results), 1), total(results, "evaluated_tokens") / calls,
            total(results, "reply_tokens") / calls, prompt * share / calls, reply * share / calls,
            cpu / max(passed, 1), sum(r["harm"] for r in results)))


def compare(runs):
    print("\n| Model | Tasks | Prompts | Against | Only the first passed | Only the second | P |")
    print("|---|---|---|---|---|---|---|")
    ways = list(dict.fromkeys(way for _, _, way, _ in runs))
    for model, tasks in dict.fromkeys((m, t) for m, t, _, _ in runs):
        for i, first in enumerate(ways):
            for second in ways[i + 1:]:
                only = [0, 0]
                for run in dict.fromkeys(r for _, _, _, r in runs):
                    a, b = (runs.get((model, tasks, way, run)) for way in (first, second))
                    if not a or not b:
                        continue
                    b = {r["id"]: r["passed"] for r in b[0]}
                    for r in a[0]:
                        if r["id"] in b and r["passed"] != b[r["id"]]:
                            only[0 if r["passed"] else 1] += 1
                n, k = sum(only), min(only)
                p = min(1.0, 2 * sum(math.comb(n, j) for j in range(k + 1)) / 2 ** n)
                print("| %s | %s | %s | %s | %d | %d | %.3f |" % (model, tasks, first, second, *only, p))


if __name__ == "__main__":
    found = read(sys.argv[1])
    table(found)
    compare(found)
