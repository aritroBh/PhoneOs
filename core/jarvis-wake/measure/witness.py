#!/usr/bin/env python3
"""How good a second witness a speech recogniser is, after a report of the engine: does it find
the name in the same sound, and how well does it hear the request?

    python witness.py --set SET --streams STREAMS --work SCORES --cache CACHE

Stands in for Apple's recogniser with nvidia/parakeet-tdt-0.6b-v2 (CC BY 4.0) in sherpa-onnx's
int8 export; used here only. SET, STREAMS and SCORES are those of `table.py`. The development
half only: from this the lead (`KeywordWakeWord.lead`) and the letters the name may be off
(`LETTERS_OFF` in `jarvis-voice/src/parse.rs`) were chosen. The rule for the name is the one of
that file: the nearest of the first six words.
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


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--set", type=Path, required=True)
    p.add_argument("--streams", type=Path, required=True)
    p.add_argument("--work", type=Path, required=True)
    p.add_argument("--cache", type=Path, required=True)
    p.add_argument("--threshold", type=float, default=0.5)
    p.add_argument("--phrases", type=int, default=200, help="about this many of each recording")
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
    for name in ("dev-near-quiet", "dev-near-snr10", "dev-far-quiet", "dev-far-snr10"):
        path = a.set / "streams" / f"{name}.wav"
        _, t, s = run(a.engine, a.model, True, a.work, path)
        x, _ = sf.read(path, dtype="float32")
        said = [d for d in scenes if d["stream"] == name and d["kind"] == "wake"]
        said = said[:: max(1, len(said) // a.phrases)]
        reports = []
        for d in said:
            at = t[(t >= d["start"]) & (t <= d["end"] + LATE) & (s >= a.threshold)]
            if len(at):
                reports.append((float(at[0]), d))
        with_phrase = hear([(x, at - LEAD, d["end"] + 0.5) for at, d in reports])
        asked = [(at, d) for at, d in reports if len(words(d["text"])) > 2]
        without = hear([(x, at, d["end"] + 0.5) for at, d in asked])
        off = [nearest(h) for h in with_phrase]
        share = [100 * np.mean([o <= k for o, _ in off]) for k in range(4)]
        found = [(h, i, d) for h, (o, i), (_, d) in zip(with_phrase, off, reports) if o <= 2 and len(words(d["text"])) > 2]
        same = np.mean([h[i + 1 :] == words(d["text"])[2:] for h, i, d in found])
        alone = np.mean([h == words(d["text"])[2:] for h, (_, d) in zip(without, asked)])
        print(f"{name}: {len(reports)} reports; the name within 0/1/2/3 letters: {' '.join(f'{v:.0f} %' for v in share)}; "
              f"request word for word: from the report on {100 * alone:.0f} % of {len(asked)}, "
              f"with the phrase {100 * same:.0f} % of {len(found)}", flush=True)

    alarms, hours, places = [], 0.0, Counter()
    lines = (a.streams / "manifest-negatives-en-US.jsonl").read_text().splitlines()
    for line in lines:
        d = json.loads(line)
        places[d["category"]] += 1
        if places[d["category"]] % 2:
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
                alarms.append((x[max(0, int((at - LEAD) * RATE)) : int((at + 4.0) * RATE)], 0.0, 9.0))
    off = [nearest(h)[0] for h in hear(alarms)]
    print(f"false reports: {len(off)} in {hours:.1f} h; the name within 0/1/2/3 letters: {' '.join(str(sum(o <= k for o in off)) for k in range(4))}")


if __name__ == "__main__":
    main()
