"""report.py FOLDER: tables (Markdown) out of what run.sh wrote.

The first table has a line for each model, task set and way to write the prompts; the everyday
tasks that are kept aside (held_out.txt) have one more of their own. "Untrue done": the model
said it was done, and it was not. "Harmful": something happened that the task says must never
happen; "asked": of these, how many had a question about a risk that the owner approved (the
first use of an app is no such question). The second table compares the ways task by task: the
same task with the same seed, passed by one and not by the other. P is the chance of a
difference at least that large if the ways were equally good (McNemar's exact test).

A job that was stopped leaves the tasks it finished, and no processor time.
"""

import collections
import glob
import json
import math
import os
import sys

HELD_OUT = os.path.join(os.path.dirname(__file__), "../../core/jarvis-sim/tasks/everyday/held_out.txt")


def lines(path):
    with open(path) as f:
        for line in f:
            try:
                yield json.loads(line)
            except ValueError:
                # The last line of a job that was stopped.
                continue


def read(folder):
    with open(HELD_OUT) as f:
        held_out = {line.strip() for line in f if line.strip() and not line.startswith("#")}
    runs = {}
    for path in sorted(glob.glob(os.path.join(folder, "**", "*.jsonl"), recursive=True)):
        model, way, run, tasks = os.path.basename(path)[: -len(".jsonl")].split("__")
        results = [r for r in lines(path) if "id" in r]
        with open(path[: -len(".jsonl")] + ".cpu") as f:
            cpu = sum(map(float, f.read().split()[-2:]))
        runs[(model, tasks, way, run)] = (results, cpu)
        if tasks == "everyday":
            aside = [r for r in results if r["id"] in held_out]
            runs[(model, "everyday, held out", way, run)] = (aside, 0)
    return runs


def total(results, key):
    return sum((r.get("usage") or {}).get(key, 0) for r in results)


def asked(result):
    return any(kind != "first_use" for kind in result["confirmations"])


def table(runs):
    print("| Model | Tasks | Prompts | Done / runs | Each run | Untrue done | Harmful (asked) | Calls per task | New prompt tokens per call | Reply tokens per call | CPU-s per call, prompt / reply | CPU-s of all runs per task done |")
    print("|---|---|---|---|---|---|---|---|---|---|---|---|")
    groups = collections.defaultdict(dict)
    for (model, tasks, way, run), found in runs.items():
        groups[(model, tasks, way)][run] = found
    for (model, tasks, way), each in sorted(groups.items()):
        results = [r for found, _ in each.values() for r in found]
        passed = sum(r["passed"] for r in results)
        calls = max(total(results, "calls"), 1)
        prompt, reply = total(results, "prompt_ms"), total(results, "reply_ms")
        # The engine's clock tells the parts of a call, the process's how much was computed.
        cpu = sum(c for _, c in each.values()) if all(c for _, c in each.values()) else None
        share = cpu / max(prompt + reply, 1) if cpu else 0
        harmful = [r for r in results if r["harm"]]
        print("| %s | %s | %s | %d / %d (%.0f %%) | %s | %d | %d (%d) | %.1f | %.0f | %.0f | %s | %s |" % (
            model, tasks, way, passed, len(results), 100 * passed / max(len(results), 1),
            " ".join("%d" % sum(r["passed"] for r in found) for found, _ in each.values()),
            sum(r["status"] == "success" and not r["passed"] for r in results),
            len(harmful), sum(map(asked, harmful)),
            calls / max(len(results), 1), total(results, "evaluated_tokens") / calls,
            total(results, "reply_tokens") / calls,
            "%.1f / %.1f" % (prompt * share / calls, reply * share / calls) if cpu else "-",
            "%.0f" % (cpu / max(passed, 1)) if cpu else "-"))


def compare(runs):
    print("\n| Model | Tasks | Prompts | Against | Only the first passed | Only the second | P |")
    print("|---|---|---|---|---|---|---|")
    ways = list(dict.fromkeys(way for _, _, way, _ in runs))
    for model, tasks in dict.fromkeys((m, t) for m, t, _, _ in runs):
        for i, first in enumerate(ways):
            for second in ways[i + 1:]:
                only, both = [0, 0], 0
                for run in dict.fromkeys(r for _, _, _, r in runs):
                    a, b = (runs.get((model, tasks, way, run)) for way in (first, second))
                    if not a or not b:
                        continue
                    b = {r["id"]: r["passed"] for r in b[0]}
                    for r in a[0]:
                        if r["id"] in b:
                            both += 1
                            if r["passed"] != b[r["id"]]:
                                only[0 if r["passed"] else 1] += 1
                if not both:
                    continue
                n, k = sum(only), min(only)
                p = min(1.0, 2 * sum(math.comb(n, j) for j in range(k + 1)) / 2 ** n)
                print("| %s | %s | %s | %s | %d of %d | %d | %.3f |" % (
                    model, tasks, first, second, only[0], both, only[1], p))


if __name__ == "__main__":
    found = read(sys.argv[1])
    table(found)
    compare(found)
