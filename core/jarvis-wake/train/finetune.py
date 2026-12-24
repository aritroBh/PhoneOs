#!/usr/bin/env python3
"""Teaches the wake-word network "hey Jarvis".

    python finetune.py --base hey_livekit.onnx --speech DIR --background DIR --out DIR

The network is the small causal Conformer of LiveKit WakeWord 2 (Apache-2.0), whose encoder was
trained on a great deal of speech; the starting weights are its published "hey livekit" model.
Only the last two of the encoder's four blocks and the head are trained. Everything it hears is
put in a random room, with noise, music or other people talking, at a random level.

A second stage goes on from the first with the sounds that still fooled it (`mine.py`):

    python finetune.py ... --resume run1/last.pt --mined mined.npy --out DIR

Rows are 2.56 s long and scored at their last eight 80 ms steps. In a row with the phrase, steps
up to 0.5 s after its end should fire and steps more than 0.25 s before its end should not; no
step of any other row should.
"""

import argparse
import copy
import json
import math
import random
import time
from pathlib import Path

import numpy as np
import onnx
import torch
import torch.nn.functional as F
from livekit.wakeword_train.augment import GpuNoise, augment, robust_aug
from livekit.wakeword_train.nn import Detector, Encoder
from onnx import numpy_helper

RATE = 16_000
WINDOW = 40_960  # 2.56 s
SCORED = 8


def load_onnx(path):
    """The network with the weights of a published streaming ONNX file. Weights of matrix
    products lost their names in the export; they are there in graph order, transposed."""
    graph = onnx.load(path).graph
    ini = {i.name: numpy_helper.to_array(i) for i in graph.initializer}
    det = Detector(Encoder())
    state = det.state_dict()
    for n in state:
        source = "enc." + n.removeprefix("encoder.") if n.startswith("encoder.") else n
        if source in ini:
            state[n] = torch.from_numpy(np.array(ini[source])).reshape(state[n].shape)
    mats = [ini[i] for node in graph.node if node.op_type == "MatMul" for i in node.input if i.startswith("onnx::MatMul")]
    names = ["encoder.lin.weight"]
    for b in range(4):
        names += [f"encoder.blocks.{b}.{n}.weight" for n in ("ff1.1", "ff1.4", "qkv", "o", "pw1", "pw2", "ff2.1", "ff2.4")]
    names += ["encoder.out.weight", "head.attention.in_proj_weight"]
    assert len(names) == len(mats)
    for n, a in zip(names, mats):
        assert state[n].shape == a.T.shape, n
        state[n] = torch.from_numpy(a.T.copy())
    det.load_state_dict(state)
    return det


def shoebox_rooms(n, seed, length=8000):
    """Impulse responses of random rectangular rooms by the image-source method: no recording,
    so no licence, and none of the rooms of the test set."""
    rng = np.random.default_rng(seed)
    out = np.zeros((n, length), np.float32)
    grid = np.stack(np.meshgrid(*[np.arange(-6, 7)] * 3, indexing="ij"), -1).reshape(-1, 3)
    signs = np.stack(np.meshgrid(*[[0, 1]] * 3, indexing="ij"), -1).reshape(-1, 3)
    for i in range(n):
        size = rng.uniform([2.0, 2.0, 2.2], [9.0, 7.0, 3.5])
        src, mic = rng.uniform(0.3, size - 0.3), rng.uniform(0.3, size - 0.3)
        if rng.random() < 0.4:  # the phone in the hand
            mic = np.clip(src + rng.normal(0, 0.25, 3), 0.1, size - 0.1)
        reflect = rng.uniform(0.55, 0.93)
        for s in signs:
            image = (1 - 2 * s) * src + 2 * grid * size
            dist = np.linalg.norm(image - mic, axis=1)
            bounces = np.abs(2 * grid - s).sum(1)
            at = np.rint(dist / 343.0 * RATE).astype(int)
            gain = reflect**bounces / np.maximum(dist, 0.1) * rng.choice([-1, 1], len(at), p=[0.1, 0.9])
            ok = at < length
            np.add.at(out[i], at[ok], gain[ok])
        h = np.roll(out[i], -int(np.argmax(np.abs(out[i]))))
        out[i] = h / max(1e-6, np.abs(h).max())
    return out


class Clips:
    def __init__(self, path):
        z = np.load(path)
        self.audio, self.offsets, self.lengths, self.who = z["audio"], z["offsets"], z["lengths"], z["who"]
        self.by_who = {}
        for i, w in enumerate(self.who):
            self.by_who.setdefault(str(w), []).append(i)

    def __len__(self):
        return len(self.offsets)

    def __getitem__(self, i):
        return self.audio[self.offsets[i] : self.offsets[i] + self.lengths[i]]


def stretch(x, rng):
    """Another speed and pitch (0.85 to 1.18), as another speaker has."""
    if rng.random() < 0.4:
        return x
    f = rng.uniform(0.85, 1.18)
    return np.interp(np.arange(int(len(x) / f)) * f, np.arange(len(x)), x).astype(np.int16)


class Batches:
    def __init__(self, speech_dir, background, rows, seed, mined=None):
        self.wake, self.near, self.after = (Clips(speech_dir / f"{k}.npz") for k in ("wake", "near", "after"))
        self.talk = np.load(background / "speech.npy", mmap_mode="r")
        self.rows, self.rng = rows, np.random.default_rng(seed)
        self.mined = np.load(mined, mmap_mode="r") if mined else None

    def crop(self):
        at = int(self.rng.integers(len(self.talk) - WINDOW))
        return self.talk[at : at + WINDOW]

    def __call__(self):
        rng, (n_wake, n_near, n_talk, n_noise) = self.rng, self.rows
        x = np.zeros((sum(self.rows), WINDOW), np.int16)
        ends = np.full(len(x), -1, np.int64)
        r = 0
        for _ in range(n_wake):
            c = stretch(self.wake[int(rng.integers(len(self.wake)))], rng)
            end = WINDOW - int(rng.uniform(0.0, 0.6) * RATE)
            a = max(0, end - len(c))
            if rng.random() < 0.25:  # said after other talk
                before = self.crop()[: max(0, a - int(rng.uniform(0.05, 0.6) * RATE))]
                x[r, : len(before)] = before * float(rng.uniform(0.1, 0.8))
            x[r, a:end] = c[len(c) - (end - a) :]
            if rng.random() < 0.6:  # the request follows at once
                follow = self.after[int(rng.integers(len(self.after)))]
                b = end + int(rng.uniform(0.0, 0.25) * RATE)
                x[r, b:] = follow[: max(0, WINDOW - b)] if b < WINDOW and len(follow) >= WINDOW - b else x[r, b:]
            ends[r] = end
            r += 1
        for _ in range(n_near):
            c = stretch(self.near[int(rng.integers(len(self.near)))], rng)
            end = WINDOW - int(rng.uniform(-0.3, 1.0) * RATE)
            # A short one may begin only after the window: then the row is the room alone.
            a = max(0, end - len(c))
            b = max(a, min(WINDOW, end))
            x[r, a:b] = c[a - (end - len(c)) : b - (end - len(c))]
            r += 1
        for i in range(n_talk):
            # In the second stage two of three are sounds it answered to.
            hard = self.mined is not None and i % 3
            x[r] = self.mined[int(rng.integers(len(self.mined)))] if hard else self.crop()
            r += 1
        babble = np.stack([self.crop() for _ in range(len(x))])
        return torch.from_numpy(x), torch.from_numpy(ends), torch.from_numpy(babble)


def labels(ends, steps):
    t, e = steps[None].float(), ends[:, None].float()
    has = (ends >= 0)[:, None]
    fire = has & (t >= e) & (t <= e + 0.5 * RATE)
    counts = ~has | fire | (t < e - 0.25 * RATE)
    return fire.float(), counts.float()


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--base", type=Path, required=True)
    p.add_argument("--speech", type=Path, required=True)
    p.add_argument("--background", type=Path, required=True, help="speech.npy and noise.npy, 16-bit 16 kHz")
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--steps", type=int, default=3000)
    p.add_argument("--rows", type=int, nargs=4, default=(36, 28, 52, 12), metavar=("WAKE", "NEAR", "TALK", "NOISE"))
    p.add_argument("--blocks", type=int, default=2, help="how many of the encoder's last blocks are trained")
    p.add_argument("--resume", type=Path)
    p.add_argument("--mined", type=Path, help="rows of mine.py")
    p.add_argument("--rate", type=float, default=1.0, help="times the usual learning rates")
    p.add_argument("--seed", type=int, default=0)
    p.add_argument("--save-every", type=int, default=500)
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    torch.manual_seed(a.seed)
    random.seed(a.seed)
    det = load_onnx(a.base)
    if a.resume:
        det.load_state_dict(torch.load(a.resume))
    aug = robust_aug(p_babble=0.2)
    noise = GpuNoise(np.load(a.background / "noise.npy", mmap_mode="r").astype(np.float16) / 32768, "cpu")
    rooms = torch.from_numpy(shoebox_rooms(400, a.seed))
    batches = Batches(a.speech, a.background, a.rows, a.seed, a.mined)
    det.train()
    for q in det.encoder.parameters():
        q.requires_grad_(False)
    encoder = [q for m in [*det.encoder.blocks[-a.blocks :], det.encoder.out] for q in m.parameters()]
    for q in encoder:
        q.requires_grad_(True)
    groups = [{"params": [*det.head.parameters(), *det.norm.parameters()], "lr": 5e-4 * a.rate}, {"params": encoder, "lr": 1e-4 * a.rate}]
    opt = torch.optim.AdamW(groups, weight_decay=0.01)
    warmup = 150
    sched = torch.optim.lr_scheduler.LambdaLR(
        opt, lambda s: min(1.0, (s + 1) / warmup) * 0.5 * (1 + math.cos(math.pi * min(1.0, s / a.steps)))
    )
    ema = copy.deepcopy(det).eval()
    noise_only = torch.zeros(sum(a.rows), dtype=torch.bool)
    noise_only[len(noise_only) - a.rows[3] :] = True
    gen = torch.Generator().manual_seed(a.seed)
    steps = torch.from_numpy(det.encoder.frame_end_samples(WINDOW // 1280)[-SCORED:].copy())
    t0, seen = time.time(), []
    for step in range(a.steps):
        x, ends, babble = batches()
        xa, _ = augment(x.float() / 32767, aug, noise, rooms, babble=babble.float() / 32767, gen=gen, noise_only=noise_only)
        logits = det.head_windows(det.encoder(xa), last=SCORED)
        y, counts = labels(ends, steps)
        weight = counts * torch.where(y > 0, 1.0, 1.0 + 3.0 * step / a.steps)
        loss = (F.binary_cross_entropy_with_logits(logits, y, reduction="none") * weight).sum() / weight.sum()
        opt.zero_grad(set_to_none=True)
        loss.backward()
        torch.nn.utils.clip_grad_norm_([q for g in opt.param_groups for q in g["params"]], 5.0)
        opt.step()
        sched.step()
        d = min(0.998, (1 + step) / (10 + step))
        with torch.no_grad():
            for e, q in zip(ema.parameters(), det.parameters()):
                if q.requires_grad:
                    e.mul_(d).add_(q, alpha=1 - d)
        seen.append(loss.item())
        if (step + 1) % 50 == 0:
            print(json.dumps({"step": step + 1, "loss": round(float(np.mean(seen[-50:])), 4), "seconds_per_step": round((time.time() - t0) / (step + 1), 2)}), flush=True)
        if (step + 1) % a.save_every == 0 or step + 1 == a.steps:
            torch.save(ema.state_dict(), a.out / f"step-{step + 1}.pt")
    torch.save(ema.state_dict(), a.out / "last.pt")


if __name__ == "__main__":
    main()
