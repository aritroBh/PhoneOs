#!/usr/bin/env python3
"""The same network run by its own tools, to check the crate's arithmetic against.

    python reference.py --base hey_livekit.onnx --weights last.pt --bias B --scale S --out DIR FILE.wav ...

Exports the trained network with LiveKit WakeWord's streaming exporter, runs it with
onnxruntime in steps of 80 ms after 2 s of silence (as that project's runtimes do), and writes
one score per line and step to DIR/<name>.txt. `Spotter::feed_scored` with the gate off gives the
same steps.
"""

import argparse
import sys
import tempfile
from pathlib import Path

import numpy as np
import onnxruntime as ort
import soundfile as sf
import torch
from livekit.wakeword_train.export import export_streaming

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "train"))
STEP = 1280


def session(base, weights, bias, scale):
    from export import calibrated
    from finetune import load_onnx

    det = load_onnx(base)
    if weights:
        det.load_state_dict(torch.load(weights))
    det.load_state_dict(calibrated(det.state_dict(), bias, scale))
    options = ort.SessionOptions()
    options.intra_op_num_threads = 1
    with tempfile.TemporaryDirectory() as d:
        return ort.InferenceSession(str(export_streaming(det, Path(d) / "model.onnx")), options)


def scores(s, x):
    state = {i.name: np.zeros(i.shape, np.int64 if "int64" in i.type else np.float32) for i in s.get_inputs() if i.name != "chunk"}
    names = [o.name[:-4] for o in s.get_outputs()[1:]]
    out, warm = [], np.zeros((25, STEP), np.float32)
    for chunk in np.concatenate([warm, x[: len(x) // STEP * STEP].reshape(-1, STEP)]):
        o = s.run(None, {"chunk": chunk[None], **state})
        out.append(float(np.asarray(o[0]).reshape(-1)[0]))
        state = dict(zip(names, o[1:]))
    return np.array(out[len(warm) :], np.float32)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--base", type=Path, required=True)
    p.add_argument("--weights", type=Path)
    p.add_argument("--bias", type=float, default=0.0)
    p.add_argument("--scale", type=float, default=1.0)
    p.add_argument("--seconds", type=float, help="only this much of every file")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("files", type=Path, nargs="+")
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    s = session(a.base, a.weights, a.bias, a.scale)
    for f in a.files:
        x, rate = sf.read(f, dtype="int16", frames=int(a.seconds * 16_000) if a.seconds else -1)
        assert rate == 16_000
        y = scores(s, x.astype(np.float32) / 32768.0)
        (a.out / f"{f.stem}.txt").write_text("".join(f"{v:.6f}\n" for v in y))
        print(f.stem, len(y), "steps, highest", round(float(y.max()), 4))


if __name__ == "__main__":
    main()
