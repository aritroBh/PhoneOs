"""Tables (Markdown) out of the logs of serve.py and jarvis-sim.

  report.py speed DIR     NAME.steps.jsonl of the recorded steps, one file per engine and threads
  report.py tasks DIR     NAME.steps.jsonl and NAME.eval.jsonl of whole task runs

NAME is MODEL__ENGINE__VARIANT. Runs on the everyday tasks have a VARIANT that starts with
"everyday" and get rows of their own.
"""

import collections
import glob
import json
import os
import statistics
import sys


def rows(path):
    with open(path) as f:
        return [json.loads(line) for line in f if line.strip()]


def names(folder, ending):
    for path in sorted(glob.glob(os.path.join(folder, "**", "*" + ending), recursive=True)):
        yield path, os.path.basename(path)[:-len(ending)].split("__")


def speed(folder):
    print("| Model | Engine | Threads | Steps | CPU-s per 100 new prompt tokens | CPU-s per 10 reply tokens | CPU-s before the prompt | CPU-s per step (median) | Wall s per step (median) | Busiest thread s (median) | Own memory MB |")
    print("|---|---|---|---|---|---|---|---|---|---|---|")
    for path, (model, engine, variant) in names(folder, ".steps.jsonl"):
        steps = [r for r in rows(path) if "cpu" in r]
        if not steps:
            continue
        new, reply = sum(r["new"] for r in steps), sum(r["reply"] for r in steps)
        median = lambda key: statistics.median(r[key] for r in steps)
        print("| %s | %s | %s | %d | %.2f | %.2f | %.2f | %.1f | %.1f | %.1f | %d |" % (
            model, engine, variant, len(steps), 100 * sum(r["cpu_prompt"] for r in steps) / new,
            10 * sum(r["cpu_reply"] for r in steps) / reply, median("cpu_start"), median("cpu"), median("wall"),
            median("busiest_thread"), steps[-1]["memory"]["own"]))


def tasks(folder):
    groups = collections.defaultdict(lambda: collections.Counter())
    per_task = collections.defaultdict(lambda: collections.defaultdict(str))
    each_run = collections.defaultdict(list)
    for path, (model, engine, variant) in names(folder, ".eval.jsonl"):
        if variant.startswith("everyday"):
            model += " everyday"
        g = groups[(model, engine)]
        results = [r for r in rows(path) if "id" in r]
        steps = [r for r in rows(path[:-len(".eval.jsonl")] + ".steps.jsonl")]
        g["errors"] += sum("error" in r for r in steps)
        steps = [r for r in steps if "cpu" in r]
        # The request that checks that grammars are enforced is no step of a task.
        steps = steps[1:]
        if any(r["cpu"] < 0.01 for r in steps):
            sys.exit("%s: a step without processor time was measured on the wrong process" % path)
        g["runs"] += len(results)
        each_run[(model, engine)].append("%s %d" % (variant, sum(r["passed"] for r in results)))
        g["passed"] += sum(r["passed"] for r in results)
        g["old"] += sum(not r["id"].startswith(("tool_", "open_link")) for r in results)
        g["old_passed"] += sum(r["passed"] for r in results if not r["id"].startswith(("tool_", "open_link")))
        g["calls"] += len(steps)
        for key in ("cpu", "cpu_start", "cpu_prompt", "cpu_reply", "wall", "new", "reply"):
            g[key] += sum(r[key] for r in steps)
        g["cut"] += sum(r["reply"] >= 255 for r in steps)
        # The steps of a task are found by its replies: they follow each other in the log, and calls
        # that belong to no result (the first run of a task that replays what it learned) are left out.
        at = 0
        for r in results:
            replies = (r.get("transcript") or {}).get("replies", [])
            first = next((i for i in range(at, len(steps) - len(replies) + 1)
                          if all(steps[i + k]["text"] == text for k, text in enumerate(replies))), None)
            if first is None:
                sys.exit("%s: the log does not have the replies of task %s" % (path, r["id"]))
            mine = steps[first:first + len(replies)]
            at = first + len(replies)
            if r["passed"]:
                g["cpu_passed"] += sum(s["cpu"] for s in mine)
                g["calls_passed"] += len(mine)
            per_task[r["id"]][(model, engine)] += "+" if r["passed"] else "-"
    print("| Model | Engine | Passed / runs | Each run | Without the tool tasks | Model calls | New prompt tokens per call | Reply tokens per call | CPU-s per call | of it start / prompt / reply | CPU-s of all calls per passed task | CPU-s within a passed task | Calls per passed task | Cut off | Errors |")
    print("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|")
    for (model, engine), g in sorted(groups.items()):
        c, p = max(g["calls"], 1), max(g["passed"], 1)
        print("| %s | %s | %d / %d (%.0f %%) | %s | %d / %d | %d | %.0f | %.0f | %.2f | %.2f / %.2f / %.2f | %.0f | %.0f | %.1f | %d | %d |" % (
            model, engine, g["passed"], g["runs"], 100 * g["passed"] / max(g["runs"], 1), ", ".join(each_run[(model, engine)]), g["old_passed"], g["old"], g["calls"],
            g["new"] / c, g["reply"] / c, g["cpu"] / c, g["cpu_start"] / c, g["cpu_prompt"] / c, g["cpu_reply"] / c,
            g["cpu"] / p, g["cpu_passed"] / p, g["calls_passed"] / p, g["cut"], g["errors"]))
    columns = sorted(groups)
    print("\n| Task | " + " | ".join("%s %s" % c for c in columns) + " |\n|---|" + "---|" * len(columns))
    for task in sorted(per_task):
        print("| %s | %s |" % (task, " | ".join(per_task[task][c] for c in columns)))


if __name__ == "__main__":
    {"speed": speed, "tasks": tasks}[sys.argv[1]](sys.argv[2])
