#!/usr/bin/env python3
"""Where the findings of a review stand: reads the tables in docs/reviews/<date>/*.md.

    python3 docs/reviews/status.py [2026-12-24] [--open] [--qa]

Reads the folders of all days, or the one that is named. Prints one line per area; with --open also every finding that is neither fixed nor refuted, the
serious ones first. With --qa it writes both into docs/QA.md, between the lines "findings:
begin" and "findings: end": the line per area, and the serious findings that are open.
"""
import glob, os, re, sys

args = [a for a in sys.argv[1:] if not a.startswith("--")]
day = args[0] if args else "20[0-9][0-9]-[0-9][0-9]-[0-9][0-9]"
folder = os.path.join(os.path.dirname(os.path.abspath(__file__)), day)
ORDER = {"high": 0, "medium": 1, "low": 2}
ROW = re.compile(r"^\| ([A-Z][A-Z0-9]*-\d+) \| ([^|]+) \| (.*) \| ([^|]*) \|$")
areas, left = {}, []
for path in sorted(glob.glob(os.path.join(folder, "*.md"))):
    name = os.path.basename(path)[:-3].replace("-second-reader", "")
    for line in open(path, encoding="utf-8"):
        m = ROW.match(line.strip())
        if not m or m.group(2).strip() == "note":
            continue
        ident, severity, title, state = (x.strip() for x in m.groups())
        a = areas.setdefault(name, {"all": 0, "high": 0, "done": 0, "wrong": 0, "high_open": 0})
        a["all"] += 1
        a["high"] += severity == "high"
        low = state.lower()
        if low.startswith("fixed") or low.startswith("done"):
            a["done"] += 1
        elif low.startswith("wrong") or low.startswith("refuted"):
            a["wrong"] += 1
        else:
            a["high_open"] += severity == "high"
            left.append((ORDER.get(severity, 3), ident, severity, title, state))
total = {k: sum(a[k] for a in areas.values()) for k in ("all", "high", "done", "wrong", "high_open")}
table = ["| Area | Findings | High | Fixed | Wrong | Open | High open |", "|---|---|---|---|---|---|---|"]
for name, a in sorted(areas.items()) + [("**all**", total)]:
    label = name if name.startswith("*") else f"`{name}.md`"
    table.append(f"| {label} | {a['all']} | {a['high']} | {a['done']} | {a['wrong']} | {a['all'] - a['done'] - a['wrong']} | {a['high_open']} |")
print("\n".join(table))
if "--open" in sys.argv:
    print()
    for _, ident, severity, title, state in sorted(left):
        print(f"{ident:9} {severity:7} {title[:110]}  [{state[:60]}]")
if "--qa" in sys.argv:
    qa = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "QA.md")
    text = open(qa, encoding="utf-8").read()
    high = sorted(x for x in left if x[2] == "high")
    rows = [f"| {ident} | {title} | {state} |" for _, ident, _, title, state in high]
    found = ["### High findings still open", "", "| Id | What | State |", "|---|---|---|", *rows] if rows else ["No high finding is open."]
    begin, end = "<!-- findings: begin (python3 docs/reviews/status.py --qa) -->", "<!-- findings: end -->"
    head, rest = text.split(begin)
    text = head + "\n".join([begin, *table, "", *found, end]) + rest.split(end)[1]
    open(qa, "w", encoding="utf-8").write(text)
