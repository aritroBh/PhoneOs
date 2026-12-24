"""steps.py EVAL.jsonl COUNT > steps.jsonl: picks COUNT steps out of a run of Jarvis's scripted
tasks (jarvis-sim eval builtin --json), from the shortest screens to the longest one."""

import json
import sys

steps = []
for line in open(sys.argv[1]):
    row = json.loads(line)
    for user in row.get("transcript", {}).get("prompts", []):
        steps.append({"task": row["id"], "system": row["transcript"]["system"], "user": user, "max_tokens": 256})
steps.sort(key=lambda s: (len(s["user"]), s["user"]))
count = int(sys.argv[2])
for i in range(count):
    print(json.dumps(steps[round(i * (len(steps) - 1) / (count - 1))]))
