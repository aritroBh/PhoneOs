#!/usr/bin/env python3
"""What a speech recogniser makes of the sound after a report of the engine: does it find the
name in it, as the second witness, and from where on does it hear the request best?

    python witness.py --set SET --streams STREAMS --work SCORES --cache CACHE

Stands in for Apple's recogniser with nvidia/parakeet-tdt-0.6b-v2 (CC BY 4.0) in sherpa-onnx's
int8 export; used here only. SET, STREAMS and SCORES are those of `table.py`. On the development
half it was decided where the recogniser's sound begins (`KeywordWakeWord`) and how many letters
the name may be off (`LETTERS_OFF` in `jarvis-voice/src/parse.rs`). The test half then says how
often an exchange opens at all: the engine is sure, or the recogniser finds the name. The rules
for the name and the request are those of that file: the nearest of the first six words, and what
follows it.
"""

import argparse
import concurrent.futures as cf
import json
import re
from collections import Counter
from pathlib import Path

import numpy as np
import sherpa_onnx
import soundfile as sf
from huggingface_hub import hf_hub_download

from table import HERE, LATE, QUIET, run

REPO = "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8"
REVISION = "c71fb9dd741f3f98f5149db796c59affd29341f3"
RATE = 16_000
LEAD = 1.6
# After a report the engine waits this long to become sure (`RISE` in `../src/spotter.rs`).
RISE = 0.24
FIRST_WORDS = 6


def recogniser(cache):
    file = {n: hf_hub_download(REPO, n, revision=REVISION, local_dir=cache / "parakeet")
            for n in ("encoder.int8.onnx", "decoder.int8.onnx", "joiner.int8.onnx", "tokens.txt")}
    return sherpa_onnx.OfflineRecognizer.from_transducer(
        encoder=file["encoder.int8.onnx"], decoder=file["decoder.int8.onnx"], joiner=file["joiner.int8.onnx"],
        tokens=file["tokens.txt"], num_threads=1, model_type="nemo_transducer",
    )


def words(text):
    return re.sub(r"[^a-z0-9 ]", "", text.lower().replace("-", " ")).split()


def letters_off(word, name="jarvis"):
    row = list(range(len(name) + 1))
    for i, letter in enumerate(word, 1):
        last, row = row, [i]
        for j, n in enumerate(name, 1):
            row.append(min(last[j] + 1, row[-1] + 1, last[j - 1] + (letter != n)))
    return row[-1]


def nearest(heard):
    """(letters off, which word) of the word nearest to the name."""
    return min(((letters_off(w), i) for i, w in enumerate(heard[:FIRST_WORDS])), default=(99, 0))


def request(heard):
    """What the core takes as the request from a text that holds the phrase."""
    off, i = nearest(heard)
    if off <= 2:
        return heard[i + 1 :]
    return [] if len(heard) <= 2 else heard


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--set", type=Path, required=True)
    p.add_argument("--streams", type=Path, required=True)
    p.add_argument("--work", type=Path, required=True)
    p.add_argument("--cache", type=Path, required=True)
    p.add_argument("--threshold", type=float, default=0.5)
    p.add_argument("--strict", type=float, default=0.8)
    p.add_argument("--only-test", action="store_true", help="leave the development half out")
    p.add_argument("--jobs", type=int, default=4)
    p.add_argument("--engine", type=Path, default=HERE.parent.parent / "target/release/examples/measure")
    p.add_argument("--model", type=Path, default=HERE.parent / "model/hey-jarvis.wake")
    a = p.parse_args()
    a.work.mkdir(parents=True, exist_ok=True)
    pool = cf.ThreadPoolExecutor(a.jobs)
    ears = [recogniser(a.cache) for _ in range(a.jobs)]

    def hear(jobs):
        """What the recogniser makes of each (sound, from, to)."""
        def part(k):
            out = []
            for x, start, end in jobs[k :: a.jobs]:
                stream = ears[k].create_stream()
                stream.accept_waveform(RATE, x[max(0, int(start * RATE)) : int(end * RATE)])
                ears[k].decode_stream(stream)
                out.append(words(stream.result.text))
            return out

        parts = list(pool.map(part, range(a.jobs)))
        return [parts[i % a.jobs][i // a.jobs] for i in range(len(jobs))]

    scenes = [json.loads(line) for line in (a.set / "scenes.jsonl").read_text().splitlines()]

    def is_sure(t, s, at):
        return bool((s[(t > at - 0.01) & (t < at + RISE + 0.01)] >= a.strict).any())

    def reports(name):
        """Where the engine reported each phrase of a recording, or None; whether it was sure."""
        path = a.set / "streams" / f"{name}.wav"
        _, t, s = run(a.engine, a.model, True, a.work, path)
        out = []
        for d in scenes:
            if d["stream"] == name and d["kind"] == "wake":
                at = t[(t >= d["start"]) & (t <= d["end"] + LATE) & (s >= a.threshold)]
                out.append((d, float(at[0]), is_sure(t, s, at[0])) if len(at) else (d, None, False))
        return sf.read(path, dtype="float32")[0], out

    def without_phrase(half):
        """The sound the phone would check after each false report, and whether it was sure."""
        out, hours, places = [], 0.0, Counter()
        for line in (a.streams / "manifest-negatives-en-US.jsonl").read_text().splitlines():
            d = json.loads(line)
            places[d["category"]] += 1
            if (places[d["category"]] % 2 == 1) != (half == "test"):
                continue
            path = a.streams / d["audio"]
            summary, t, s = run(a.engine, a.model, True, a.work, path)
            hours += summary["seconds"] / 3600
            silent_until, x = -1.0, None
            for at in t[s >= a.threshold]:
                if at >= silent_until:
                    silent_until = at + QUIET
                    x = sf.read(path, dtype="float32")[0] if x is None else x
                    # What the phone waits for: four seconds after the report.
                    sound = x[max(0, int((at - LEAD) * RATE)) : int((at + 4.0) * RATE)]
                    out.append(((sound, 0.0, 9.0), is_sure(t, s, at)))
        return out, hours

    if not a.only_test:
        for name in ("dev-near-quiet", "dev-near-snr10", "dev-far-quiet", "dev-far-snr10"):
            x, all_ = reports(name)
            told = [(at, d) for d, at, _ in all_ if at is not None]
            off = [nearest(h)[0] for h in hear([(x, at - LEAD, d["end"] + 0.5) for at, d in told])]
            print(f"{name}: {len(told)} reports; the name within 0/1/2/3 letters: "
                  + " ".join(f"{100 * np.mean([o <= k for o in off]):.0f} %" for k in range(4)), flush=True)
            asked = [(at, d) for at, d in told if len(words(d["text"])) > 2]
            want = [words(d["text"])[2:] for _, d in asked]
            for before in (0.0, 0.1, LEAD):
                got = hear([(x, at - before, d["end"] + 0.5) for at, d in asked])
                right = np.mean([(request(h) if before == LEAD else h) == w for h, w in zip(got, want)])
                print(f"  the request word for word, sound from {before} s before the report on: {100 * right:.0f} % of {len(asked)}", flush=True)
        alarms, hours = without_phrase("dev")
        off = [nearest(h)[0] for h in hear([sound for sound, _ in alarms])]
        print(f"false reports, dev: {len(off)} in {hours:.1f} h; the name within 0/1/2/3 letters: "
              + "/".join(str(sum(o <= k for o in off)) for k in range(4)), flush=True)

    print("\n| | not reported | reported, not opened | opened | of them sure |\n|---|---|---|---|---|")
    for distance in ("near", "far"):
        for noise in ("quiet", "snr20", "snr10", "snr5", "snr0"):
            x, all_ = reports(f"test-{distance}-{noise}")
            unsure = [(x, at - LEAD, d["end"] + 0.5) for d, at, sure in all_ if at is not None and not sure]
            found = sum(nearest(h)[0] <= 2 for h in hear(unsure)) if unsure else 0
            n, sure = len(all_), sum(sure for *_, sure in all_)
            share = [n - sure - len(unsure), len(unsure) - found, sure + found, sure]
            print(f"| {distance}, {noise} | " + " | ".join(f"{100 * v / n:.1f}" for v in share) + " |", flush=True)
    alarms, hours = without_phrase("test")
    unsure = [sound for sound, sure in alarms if not sure]
    found = sum(nearest(h)[0] <= 2 for h in hear(unsure)) if unsure else 0
    print(f"\nwithout the phrase, test: {len(alarms)} reports in {hours:.1f} h, {len(alarms) - len(unsure)} sure, {found} of the others confirmed")


if __name__ == "__main__":
    main()
