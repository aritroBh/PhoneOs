#!/usr/bin/env python3
"""The host's part of the real-model tests (real-model-qa.sh calls it; standard library only).

  machine                     processors, memory and what uses it, now
  measure URL KIND PID        what a step costs with the model at URL (KIND only names the line)
  sample PID CSV              memory and processors every 10 s until killed (PID: llama-server)
  film UDID LOG DIR ROUND     one film per test, following xcodebuild's log
  table DIR NAME              the results of the rounds DIR/NAME-1, DIR/NAME-2 … as a table

It talks to 127.0.0.1 only and reads nothing but the files it is given.
"""
import csv
import json
import os
import re
import signal
import socket
import statistics
import subprocess
import sys
import time
import urllib.request

MB = 1024 * 1024


def run(*command):
    """The command's output, empty when it fails or does not exist (Linux has no vm_stat)."""
    try:
        return subprocess.run(command, capture_output=True, text=True, timeout=30).stdout
    except (OSError, subprocess.TimeoutExpired):
        return ""


# ------------------------------------------------------------------ memory


def memory():
    """Megabytes, from vm_stat and sysctl. `available` is what macOS can hand out at once:
    free pages, pages read ahead, and file pages it can drop (the model file's among them)."""
    text = run("vm_stat")
    size = re.search(r"page size of (\d+) bytes", text)
    page = int(size.group(1)) if size else 4096
    pages = {k.strip().strip('"'): int(v) for k, v in re.findall(r"^(.+?):\s+(\d+)\.", text, re.M)}
    mb = lambda name: pages.get(name, 0) * page // MB
    swap = re.search(r"used = ([\d.]+)M", run("sysctl", "-n", "vm.swapusage"))
    return {
        "free": mb("Pages free") + mb("Pages speculative"),
        "file_backed": mb("File-backed pages"),
        "wired": mb("Pages wired down"),
        "compressed": mb("Pages occupied by compressor"),
        "swap_used": int(float(swap.group(1))) if swap else 0,
        "swapped_out": pages.get("Swapouts", 0) * page // MB,
        # 1 normal, 2 warning, 4 critical (kern.memorystatus_vm_pressure_level).
        "pressure": int(run("sysctl", "-n", "kern.memorystatus_vm_pressure_level").strip() or 0),
    }


def processes():
    """What the processes hold and use, by group: the model's server, the simulator, Xcode, the
    rest. Resident megabytes by group, percent of one processor by group (ps's average over up to
    a minute), the ten biggest and the six busiest."""
    names = ("llama-server", "simulator", "xcode", "other")
    memory_of, busy, every = dict.fromkeys(names, 0), dict.fromkeys(names, 0.0), []
    for line in run("ps", "-axo", "rss=,pcpu=,command=").splitlines():
        parts = line.split(None, 2)
        if len(parts) != 3 or not parts[0].isdigit():
            continue
        rss, percent, command = int(parts[0]) // 1024, float(parts[1].replace(",", ".")), parts[2]
        if "llama-server" in command:
            group = "llama-server"
        elif "/RuntimeRoot/" in command or "/CoreSimulator/" in command or "launchd_sim" in command:
            group = "simulator"
        elif "Xcode" in command or "xcodebuild" in command:
            group = "xcode"
        else:
            group = "other"
        memory_of[group] += rss
        busy[group] += percent
        every.append((rss, percent, command.split(" -")[0][-70:]))
    biggest = [(rss, name) for rss, _, name in sorted(every, reverse=True)[:10]]
    busiest = [(percent, name) for _, percent, name in sorted(every, key=lambda p: -p[1])[:6]]
    return memory_of, busy, biggest, busiest


def machine():
    for name in ("hw.model", "machdep.cpu.brand_string", "hw.ncpu", "hw.memsize"):
        print("%s: %s" % (name, run("sysctl", "-n", name).strip() or "?"))
    print("disk free: %s" % " ".join(run("df", "-h", "/").splitlines()[-1:]))
    print("memory, MB: %s" % ", ".join("%s %s" % kv for kv in memory().items()))
    groups, _, biggest, _ = processes()
    print("resident, MB: %s" % ", ".join("%s %d" % kv for kv in groups.items()))
    for rss, command in biggest:
        print("  %6d  %s" % (rss, command))
    print_load()


def print_load():
    _, groups, _, busiest = processes()
    print("load: %s; percent of one processor: %s" % (
        " ".join("%.1f" % load for load in os.getloadavg()), ", ".join("%s %.0f" % kv for kv in groups.items())))
    for percent, command in busiest:
        print("  %5.0f%%  %s" % (percent, command))


def sample(pid, path):
    with open(path, "w", newline="") as f:
        out = None
        while True:
            row = {"time": time.strftime("%H:%M:%S")}
            row.update(memory())
            held, busy = processes()[:2]
            row.update({"rss_" + k: v for k, v in held.items()})
            row.update({"cpu_" + k: round(v) for k, v in busy.items()})
            if out is None:
                out = csv.DictWriter(f, row.keys())
                out.writeheader()
            out.writerow(row)
            f.flush()
            time.sleep(10)


# ------------------------------------------------------------------ speed

# Longest one reply may take, in seconds: as long as RealModelAgentTests waits for one. Where the
# model is slower than that, no task can be done with it.
LIMIT = float(os.environ.get("JARVIS_MEASURE_LIMIT", "300"))


def ask(url, system, user, reply_tokens):
    body = {
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
        "max_tokens": reply_tokens, "temperature": 0, "stream": False, "cache_prompt": True,
        # A reply of a fixed length, whatever the model would like to say.
        "ignore_eos": True,
    }
    request = urllib.request.Request(url + "/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    start = time.monotonic()
    with urllib.request.urlopen(request, timeout=LIMIT) as response:
        answer = json.load(response)
    return time.monotonic() - start, answer.get("timings", {})


def measure(url, kind, pid):
    """A step as the core asks for it: the same instructions every time (about 600 tokens; the
    server keeps them evaluated), a screen that is new (15 lines, about 300 tokens; the recorded
    ones of Apple's apps were 200 to 400), and a reply of 30 tokens (complete replies were 19 to
    91, core/jarvis-agent/src/prompt.rs)."""
    system = "You operate the owner's iPhone one action at a time to finish their task. " + " ".join(
        "Rule %d: use only the numbers that are listed on the current screen, they change." % i for i in range(1, 29))

    def screen(n):
        lines = ['[%d] Button "Row %d of list %d, switched %s"' % (i, i * 7 + n, n, "on" if i % 2 else "off") for i in range(1, 16)]
        return "Task: turn on the switch in row %d\nCurrent screen:\n%s\nYour JSON reply:" % (n, "\n".join(lines))

    try:
        first, cold = ask(url, system, screen(1), 30)
        print_load()
        steps = [ask(url, system, screen(n), 30) for n in (2, 3)]
    except OSError as why:  # no answer in time, or the server is gone
        print("%s: not usable, %s" % (kind, "no reply within %g s" % LIMIT if isinstance(why, socket.timeout) else repr(why)))
        sys.exit(1)
    typical = statistics.mean(seconds for seconds, _ in steps)
    timings = steps[-1][1]
    print("%s: typical step %.1f s (first %.1f s; %d of %d prompt tokens evaluated at %.0f per s, reply at %.1f per s)" % (
        kind, typical, first, timings.get("prompt_n", 0), timings.get("prompt_n", 0) + timings.get("cache_n", 0),
        timings.get("prompt_per_second", 0), timings.get("predicted_per_second", 0)))
    print("  the first request: %d prompt tokens at %.0f per s" % (cold.get("prompt_n", 0), cold.get("prompt_per_second", 0)))
    print("  memory with the model loaded, MB: %s" % ", ".join("%s %s" % kv for kv in memory().items()))
    print("  resident, MB: %s" % ", ".join("%s %d" % kv for kv in processes()[0].items()))
    footprint = re.search(r"Footprint: (.+?)(?:\s\(|$)", run("footprint", pid), re.M)
    if footprint:
        print("  llama-server footprint (without the model file's pages): %s" % footprint.group(1))


# ------------------------------------------------------------------ film


def film(udid, log, folder, round_number):
    recorder, stop = [None], [False]

    def end():
        if recorder[0] and recorder[0].poll() is None:
            # simctl writes the end of the file on SIGINT.
            recorder[0].send_signal(signal.SIGINT)
            try:
                recorder[0].wait(20)
            except subprocess.TimeoutExpired:
                recorder[0].kill()
        recorder[0] = None

    def asked(*_):
        stop[0] = True

    signal.signal(signal.SIGINT, asked)
    signal.signal(signal.SIGTERM, asked)
    while not stop[0] and not os.path.exists(log):
        time.sleep(0.5)
    if stop[0]:
        return
    with open(log, errors="replace") as lines:
        while not stop[0]:
            line = lines.readline()
            if not line:
                time.sleep(0.2)
                continue
            started = re.search(r"Test Case '-\[\S+ (\w+)\]' started", line)
            if started:
                end()
                path = os.path.join(folder, "%s.%s.mp4" % (started.group(1), round_number))
                recorder[0] = subprocess.Popen(
                    ["xcrun", "simctl", "io", udid, "recordVideo", "--codec", "h264", "--force", path],
                    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            elif re.search(r"Test Case '-\[\S+ \w+\]' (passed|failed|skipped)", line):
                end()
    end()


# ------------------------------------------------------------------ results


def results(root, run):
    """What the tests attached for every task, with the round it is from; and the tests that left
    nothing: skipped before they began, or broken."""
    found = []
    for name in sorted(os.listdir(root)):
        number = re.fullmatch(re.escape(run) + r"-(\d+)", name)
        if not number:
            continue
        rows = attached(os.path.join(root, name, "attachments"))
        rows += without_result(os.path.join(root, name, "xcodebuild-test.log"), {r.get("test") for r in rows})
        found += [dict(row, round=int(number.group(1))) for row in rows]
    return found


def attached(folder):
    manifest = os.path.join(folder, "manifest.json")
    if not os.path.exists(manifest):
        return []
    with open(manifest) as f:
        tests = json.load(f)
    rows = []
    for test in tests:
        for attachment in test.get("attachments", []):
            # The export writes "real-add-contact.real-task_0_<id>.json" for the attachment
            # "real-add-contact.real-task.json".
            if ".real-task" not in (attachment.get("suggestedHumanReadableName") or ""):
                continue
            with open(os.path.join(folder, attachment["exportedFileName"])) as f:
                rows.append(json.load(f))
    return rows


def without_result(log, known):
    """The log's tests that are not in `known`: "Test skipped - not started: …" is what a test says
    that did not begin; a test that broke says something else, and has no result to show."""
    if not os.path.exists(log):
        return []
    with open(log, errors="replace") as f:
        text = f.read()
    rows = []
    for name in dict.fromkeys(re.findall(r"Test Case '-\[JarvisUITests\.RealModel\w+ (\w+)\]' started", text)):
        if name in known:
            continue
        skipped = re.search(r"JarvisUITests\.\w+ %s\] : Test skipped - (?:not started: )?(.+)" % name, text)
        broken = re.search(r"error: -\[JarvisUITests\.\w+ %s\] : (.+)" % name, text)
        end, why = ("not started", skipped.group(1)) if skipped else ("no result", broken.group(1) if broken else "the test ended without one")
        rows.append({"name": name, "test": name, "words": "", "end": end, "why": why, "evidence": "", "status": "", "summary": "",
                     "steps": 0, "questions": [], "ms": {}})
    return rows


def table(root, run):
    rows = results(root, run)
    if not rows:
        print("No task left a result.")
        return
    with open(os.path.join(root, run + ".json"), "w") as f:
        json.dump(rows, f, indent=1, sort_keys=True)
    begun = [r for r in rows if r["end"] not in ("not started", "no result")]
    heading = "%d of %d finished" % (sum(r["end"] == "finished" for r in begun), len(begun))
    for end, words in (("not started", "not started"), ("no result", "without a result")):
        if any(r["end"] == end for r in rows):
            heading += ", %d %s" % (sum(r["end"] == end for r in rows), words)
    print("### Real tasks: %s\n" % heading)
    print("| Task | End | Steps | Model calls | Seconds per step: model / runner / core | Whole run, s | Questions |")
    print("|---|---|---|---|---|---|---|")
    by_name = {}
    for r in rows:
        by_name.setdefault(r["name"], []).append(r)
    for name, runs in by_name.items():
        ends = [r["end"] for r in runs]
        end = ends[0] if len(runs) == 1 else ", ".join("%d %s" % (ends.count(e), e) for e in dict.fromkeys(ends))
        runs = [r for r in runs if r in begun]
        if not runs:
            print("| %s | %s | | | | | |" % (name, end))
            continue
        steps = [max(1, r["steps"]) for r in runs]

        def per(key, form):
            # The whole product hides its parts from the test: they are left out of its rows.
            if any(key not in r["ms"] for r in runs):
                return "not seen"
            return form % (sum(r["ms"][key] for r in runs) / sum(steps) / 1000)

        def spread(values):
            if None in values:
                return "not seen"
            return str(values[0]) if len(set(values)) == 1 else "%d to %d" % (min(values), max(values))

        print("| %s | %s | %s | %s | %s / %s / %s | %.0f | %s |" % (
            name, end, spread([r["steps"] for r in runs]),
            spread([r.get("model_calls") for r in runs]), per("model", "%.1f"), per("runner", "%.1f"), per("core", "%.3f"),
            statistics.mean(r["ms"]["whole"] for r in runs) / 1000, spread([len(r["questions"]) for r in runs])))
    for r in rows:
        print("\n**%s, round %d: %s.** %s" % (r["name"], r["round"], r["end"], r["words"]))
        if r["why"]:
            print("- why: %s" % " ".join(r["why"].split()))
        if r not in begun:
            continue
        if r["summary"] != r["why"]:
            print("- Jarvis said (%s): %s" % (r["status"], " ".join(r["summary"].split())))
        print("- iOS afterwards: %s" % r["evidence"])
        for q in r["questions"]:
            print("- asked (%s, %s): %s" % (q["category"], "yes" if q["approved"] else "no", " ".join(q["summary"].split())))


if __name__ == "__main__":
    commands = {"machine": machine, "measure": measure, "sample": sample, "film": film, "table": table}
    if len(sys.argv) < 2 or sys.argv[1] not in commands:
        sys.exit(__doc__)
    commands[sys.argv[1]](*sys.argv[2:])
