#!/usr/bin/env python3
"""Writes a trained network as the model file `jarvis-wake` reads (`src/model.rs`).

    python export.py --base hey_livekit.onnx --weights last.pt --bias B --scale S \
        --default 0.5 --strict 0.7 --out ../model/hey-jarvis.wake

The score is `sigmoid((logit - B) * S)`: B and S are chosen on the development half so that the
thresholds sit in the middle of the range (`calibrate.py`).
"""

import argparse
import struct
from pathlib import Path

import numpy as np
import torch
from finetune import load_onnx


def tensors(state):
    """Every weight in the order the reader takes them; a matrix has all weights of its first
    input first."""
    s = {k: v.detach().cpu().numpy() for k, v in state.items()}
    enc = "encoder."

    def dense(name):
        yield s[name + ".weight"].T
        yield s[name + ".bias"]

    def norm(name):
        yield s[name + ".weight"]
        yield s[name + ".bias"]

    def feed_forward(name):
        yield from norm(f"{name}.0")
        yield from dense(f"{name}.1")
        yield from dense(f"{name}.4")

    yield s[enc + "frontend.fb"]
    yield from norm(enc + "sub.0")  # one filter per channel: no other input to go first
    for depth, mix in (("sub.2", "sub.3"), ("sub.5", "sub.6")):
        yield from norm(enc + depth)
        yield s[f"{enc}{mix}.weight"][:, :, 0, 0].T
        yield s[f"{enc}{mix}.bias"]
    yield from dense(enc + "lin")
    for i in range(4):
        b = f"{enc}blocks.{i}."
        yield from feed_forward(b + "ff1")
        yield from norm(b + "ln_att")
        yield from dense(b + "qkv")
        yield from dense(b + "o")
        yield from norm(b + "ln_conv")
        yield from dense(b + "pw1")
        yield from norm(b + "dw")
        yield from norm(b + "conv_norm")
        yield from dense(b + "pw2")
        yield from feed_forward(b + "ff2")
        yield from norm(b + "ln_out")
    yield from dense(enc + "out")
    yield from norm("norm")
    for conv, ln in (("head.conv.0", "head.conv.1"), ("head.conv.3", "head.conv.4"), ("head.conv.6", "head.conv.7")):
        yield s[conv + ".weight"].transpose(2, 1, 0)
        yield s[conv + ".bias"]
        yield s[ln + ".weight"].T
        yield s[ln + ".bias"].T
    yield s["head.attention.in_proj_weight"].T
    yield s["head.attention.in_proj_bias"]
    yield from dense("head.attention.out_proj")
    yield from norm("head.attn_norm")
    yield s["head.out.weight"]
    yield s["head.out.bias"]


def checksum(data):
    """FNV-1a, 32 bits."""
    h = 0x811C9DC5
    for b in data:
        h = ((h ^ b) * 0x01000193) & 0xFFFFFFFF
    return h


def model_bytes(state, default, strict):
    flat = np.concatenate([np.ascontiguousarray(t).reshape(-1) for t in tensors(state)])
    half = flat.astype("<f2")
    assert np.isfinite(half).all()
    fe = "encoder.frontend.mel_"
    head = b"JARVWAKE" + struct.pack("<II", 1, len(flat))
    head += struct.pack("<5f", *(float(state[fe + n]) for n in ("floor", "offset", "scale")), default, strict)
    body = head + half.tobytes()
    return body + struct.pack("<I", checksum(body))


def calibrated(state, bias, scale):
    state = dict(state)
    state["head.out.weight"] = state["head.out.weight"] * scale
    state["head.out.bias"] = (state["head.out.bias"] - bias) * scale
    return state


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--base", type=Path, required=True)
    p.add_argument("--weights", type=Path, help="a checkpoint of finetune.py (default: the base itself)")
    p.add_argument("--bias", type=float, default=0.0)
    p.add_argument("--scale", type=float, default=1.0)
    p.add_argument("--default", type=float, default=0.5)
    p.add_argument("--strict", type=float, default=0.7)
    p.add_argument("--out", type=Path, required=True)
    a = p.parse_args()
    det = load_onnx(a.base)
    if a.weights:
        det.load_state_dict(torch.load(a.weights))
    data = model_bytes(calibrated(det.state_dict(), a.bias, a.scale), a.default, a.strict)
    a.out.write_bytes(data)
    print(a.out, len(data), "bytes")


if __name__ == "__main__":
    main()
