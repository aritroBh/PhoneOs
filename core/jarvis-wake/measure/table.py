#!/usr/bin/env python3
"""Misses and false alarms of the engine, as `README.md` shows them.

    cargo build --release -p jarvis-wake --example measure        (from core/)
    python table.py --set SET --streams STREAMS --work DIR [--half test] [--no-gate]
        [--thresholds 0.5,0.8] [--model ../model/hey-jarvis.wake]

SET is what `build_set.py` wrote. STREAMS is the public benchmark OpenVoiceOS/ww-stream-bench at
revision fae1377209b9fc083b4a1dad815d58cbea3399e3: half-hour recordings of ordinary sound without
the phrase (`negatives/en-US`, `negatives/shared`), two recordings with it and one with the name
alone.

The engine itself runs over every recording (the example `measure`, which keeps every score);
this script only counts. The half `dev` is what the thresholds were chosen on: the dev half of SET
and every second recording without the phrase. The half `test` is the other half of both, and the
three public recordings. A phrase counts as heard when the engine fires from its
first sample until 1.2 s after its last; after a detection the engine is silent for 2 s.
"""

import argparse
import concurrent.futures as cf
import json
import subprocess
import tempfile
from collections import defaultdict
from pathlib import Path

import numpy as np
import soundfile as sf

HERE = Path(__file__).resolve().parent
LATE, QUIET = 1.2, 2.0
PUBLIC = {
    "tigregotico-hey_jarvis": "public, 400 clips",
    "synthetic-wakewords-hey_jarvis": "public, 400 clips (2)",
    "picovoice-jarvis": "public, people saying only “Jarvis”",
}


def run(engine, model, gate, work, path):
    """Every score of the engine over one recording: (summary, times, scores)."""
    kept = work / (str(path).strip("/").replace("/", "__") + ("" if gate else ".nogate") + ".npz")
    if kept.exists():
        z = np.load(kept)
        return json.loads(str(z["summary"])), z["t"], z["s"]
    with tempfile.TemporaryDirectory(dir=work) as d:
        wav = path
        if path.suffix != ".wav":
            wav = Path(d) / "x.wav"
            x, rate = sf.read(path, dtype="int16")
            sf.write(wav, x, rate, subtype="PCM_16")
        out = subprocess.run([engine, model, "--scores", *([] if gate else ["--no-gate"]), wav], check=True, capture_output=True, text=True)
    line = json.loads(out.stdout)
    heard = np.array(line.pop("heard"), np.float32).reshape(-1, 2)
    np.savez_compressed(kept, summary=json.dumps(line), t=heard[:, 0], s=heard[:, 1])
    return line, heard[:, 0], heard[:, 1]


def fired(t, s, threshold):
    """How often the engine reports something."""
    n, silent_until = 0, -1.0
    for at in t[s >= threshold]:
        if at >= silent_until:
            n, silent_until = n + 1, at + QUIET
    return n


def highest(t, s, spans):
    """The highest score of each phrase."""
    out = []
    for start, end in spans:
        inside = s[(t >= start) & (t <= end + LATE)]
        out.append(inside.max() if len(inside) else 0.0)
    return np.array(out)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--set", type=Path, required=True)
    p.add_argument("--streams", type=Path, required=True)
    p.add_argument("--work", type=Path, required=True, help="keeps the scores, so that a second run is quick")
    p.add_argument("--half", choices=("dev", "test"), default="test")
    p.add_argument("--no-gate", action="store_true")
    p.add_argument("--thresholds", default="0.5,0.8")
    p.add_argument("--jobs", type=int, default=4)
    p.add_argument("--engine", type=Path, default=HERE.parent.parent / "target/release/examples/measure")
    p.add_argument("--model", type=Path, default=HERE.parent / "model/hey-jarvis.wake")
    a = p.parse_args()
    a.work.mkdir(parents=True, exist_ok=True)
    thresholds = [float(t) for t in a.thresholds.split(",")]

    # What to run: (table, row, recording, phrases or None).
    jobs = []
    scenes, words = defaultdict(list), defaultdict(list)
    for line in (a.set / "scenes.jsonl").read_text().splitlines():
        d = json.loads(line)
        if d["split"] == a.half:
            scenes[d["stream"], d["kind"]].append((d["start"], d["end"]))
            words[d["stream"], d["kind"]].append(d["text"])
    for (stream, kind), spans in sorted(scenes.items()):
        jobs.append((kind, stream.removeprefix(f"{a.half}-"), a.set / "streams" / f"{stream}.wav", spans))
    if a.half == "test":
        for name in PUBLIC:
            d = json.loads((a.streams / f"manifest-{name}.jsonl").read_text().splitlines()[0])
            kind = "public" if "hey" in name else "name"
            jobs.append((kind, name, a.streams / d["audio"], list(zip(d["onsets"], d["ends"]))))
    lines = (a.streams / "manifest-negatives-en-US.jsonl").read_text().splitlines()
    places = defaultdict(int)
    for line in lines:
        d = json.loads(line)
        n = places[d["category"]] = places[d["category"]] + 1
        if (n % 2 == 1) == (a.half == "test"):
            jobs.append(("without", d["category"], a.streams / d["audio"], None))
    for i, path in enumerate(sorted((a.set / "streams").glob("music-*.wav"))):
        if (i % 2 == 1) == (a.half == "test"):
            jobs.append(("without", "music it was never trained on", path, None))

    paths = sorted({j[2] for j in jobs})
    with cf.ThreadPoolExecutor(a.jobs) as pool:
        got = dict(zip(paths, pool.map(lambda f: run(a.engine, a.model, not a.no_gate, a.work, f), paths)))

    def table(title, unit, rows):
        print(f"\n**{title}**\n\n| | {' | '.join(f'{t:g}' for t in thresholds)} | {unit} |\n|---|{'---|' * (len(thresholds) + 1)}")
        for name, values, n in rows:
            print(f"| {name} | {' | '.join(values)} | {n} |")

    def share(kinds, missed):
        rows = []
        for kind, name, path, spans in jobs:
            if kind in kinds:
                peaks = highest(*got[path][1:], spans)
                part = [(peaks < t).mean() if missed else (peaks >= t).mean() for t in thresholds]
                rows.append((PUBLIC.get(name, name), [f"{100 * v:.1f}" for v in part], len(spans)))
        return rows

    table("“Hey Jarvis” missed, %", "phrases", share(("wake",), True))
    if a.half == "test":
        table("Public recordings with the phrase, missed, %", "phrases", share(("public",), True))
    table("Answered although only similar, % of phrases", "phrases", share(("hard", "near", "name"), False))
    said = defaultdict(list)
    for (stream, kind), spans in scenes.items():
        if kind in ("hard", "near"):
            for text, peak in zip(words[stream, kind], highest(*got[a.set / "streams" / f"{stream}.wav"][1:], spans)):
                said[text].append(peak)
    rows = [(f"“{text}”", [f"{100 * np.mean(np.array(p) >= t):.0f}" for t in thresholds], len(p)) for text, p in said.items()]
    table("The same by what was said, %", "times", sorted(rows, key=lambda r: [-float(v) for v in r[1][::-1]]))
    alarms = defaultdict(lambda: [np.zeros(len(thresholds)), 0.0])
    for kind, name, path, _ in jobs:
        if kind == "without":
            summary, t, s = got[path]
            for row in (name, "all"):
                alarms[row][0] += [fired(t, s, x) for x in thresholds]
                alarms[row][1] += summary["seconds"] / 3600
    table("False alarms per hour", "hours", [(k, [f"{n / h:.2f} ({n:.0f})" for n in v], f"{h:.1f}") for k, (v, h) in sorted(alarms.items(), key=lambda kv: (kv[0] == "all", kv[0]))])
    rows = []
    kinds = defaultdict(lambda: [0.0, 0, 0.0])
    for kind, name, path, _ in jobs:
        if kind in ("without", "wake"):
            summary = got[path][0]
            for row in (name if kind == "without" else f"test set, {name}",):
                kinds[row][0] += summary["seconds"]
                kinds[row][1] += summary["steps"]
                kinds[row][2] += summary["cpu_seconds"]
    for name, (seconds, steps, cpu) in kinds.items():
        rows.append((name, f"{100 * (1 - steps * 0.08 / seconds):.0f}", f"{seconds / 3600:.1f}"))
    print("\n**Not computed because the gate was closed, % of the time**\n\n| | % | hours |\n|---|---|---|")
    for r in rows:
        print(f"| {' | '.join(r)} |")
    total = [sum(v[i] for v in kinds.values()) for i in range(3)]
    print(f"\nProcessor time per second of sound, one thread: {total[2] / total[0]:.4f} (with the gate {'off' if a.no_gate else 'on'}).")


if __name__ == "__main__":
    main()
