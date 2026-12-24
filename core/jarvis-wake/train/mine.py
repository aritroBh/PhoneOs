#!/usr/bin/env python3
"""Finds the sounds a half-trained network still answers to, for the second stage of training.

    python mine.py --base hey_livekit.onnx --weights run1/last.pt --background DIR --out mined.npy

Runs the network over DIR/speech.npy and DIR/noise.npy (none of the phrase is in there) and keeps
2.56 s around every place where its score rises above `--above`: 16-bit rows, the highest score
first. `finetune.py --mined` puts them among its rows without the phrase.
"""

import argparse
from pathlib import Path

import numpy as np
import torch
from finetune import WINDOW, load_onnx

STEP = 1280
STRETCH, WARM, ROWS = 750, 150, 8  # steps: 60 s at a time, the first 12 s only fill the memory


def places(det, sound, above):
    """(sample, score) of every peak above `above`, at least 1 s apart."""
    n = len(sound) // STEP
    starts = np.arange(0, max(1, n - WARM), STRETCH - WARM)
    out = []
    with torch.inference_mode():
        for i in range(0, len(starts), ROWS):
            rows = np.zeros((len(starts[i : i + ROWS]), STRETCH * STEP), np.float32)
            for row, at in zip(rows, starts[i : i + ROWS]):
                piece = sound[at * STEP : (at + STRETCH) * STEP]
                row[: len(piece)] = piece / 32768.0
            scores = torch.sigmoid(det(torch.from_numpy(rows))).numpy()
            first = STRETCH - scores.shape[1]
            for at, row in zip(starts[i : i + ROWS], scores):
                row[: WARM - first] = 0.0
                while (peak := int(row.argmax())) >= 0 and row[peak] >= above:
                    out.append(((at + first + peak + 1) * STEP, float(row[peak])))
                    row[max(0, peak - 12) : peak + 13] = 0.0
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--base", type=Path, required=True)
    p.add_argument("--weights", type=Path, required=True)
    p.add_argument("--background", type=Path, required=True)
    p.add_argument("--above", type=float, default=0.3)
    p.add_argument("--most", type=int, default=20_000)
    p.add_argument("--out", type=Path, required=True)
    a = p.parse_args()
    det = load_onnx(a.base)
    det.load_state_dict(torch.load(a.weights))
    det.eval()
    rng = np.random.default_rng(0)
    rows, scores = [], []
    for name in ("speech.npy", "noise.npy"):
        sound = np.load(a.background / name, mmap_mode="r")
        found = places(det, sound, a.above)
        print(name, round(len(sound) / 16_000 / 3600, 1), "h,", len(found), "places", flush=True)
        for at, score in found:
            # The peak lies in the part of a row that is scored: its last 0.64 s.
            end = min(len(sound), at + int(rng.integers(0, 8)) * STEP)
            if end >= WINDOW:
                rows.append(sound[end - WINDOW : end])
                scores.append(score)
    order = np.argsort(scores)[::-1][: a.most]
    np.save(a.out, np.stack([rows[i] for i in order]))
    print(len(order), "rows")


if __name__ == "__main__":
    main()
