#!/usr/bin/env python3
"""Speech to train the wake-word model on: "hey Jarvis" and phrases that only sound like it.

    python make_speech.py --out DIR --cache DIR

Two synthesisers whose voices may be used for anything: Piper's LibriTTS-R and VCTK voices
(recordings under CC BY 4.0) and Kokoro (Apache-2.0). No speaker used here is in the test set
(`../measure/build_set.py`), and nor are the sentences there that must not wake it.

Writes DIR/<kind>.npz per kind (`wake`, `near`, `after`): every clip end to end as 16-bit 16 kHz
samples, with offsets, lengths and an id of the voice.
"""

import argparse
import json
import multiprocessing as mp
import os
import random
import sys
from pathlib import Path

import numpy as np
import soxr

sys.path.insert(0, str(Path(__file__).parent.parent / "measure"))
from build_set import RATE, REVISIONS, VOICES_REPO, fetch, speech_span  # noqa: E402

SEED = 7_301
KOKORO_REPO = "onnx-community/Kokoro-82M-v1.0-ONNX"
REVISIONS[KOKORO_REPO] = "1939ad2a8e416c0acfeecc08a694d14ef25f2231"

# Speakers of the test set are left out: LibriTTS-R 0-160 (dev) and 400-560 (test), VCTK 0-19 (dev)
# and 40-79 (test).
PIPER = [
    ("en/en_US/libritts_r/medium/en_US-libritts_r-medium", [*range(161, 400), *range(560, 904)]),
    ("en/en_GB/vctk/medium/en_GB-vctk-medium", [*range(20, 40), *range(80, 109)]),
]
KOKORO_VOICES = """af_alloy af_aoede af_bella af_heart af_jessica af_kore af_nicole af_nova af_river
af_sarah af_sky am_adam am_echo am_eric am_fenrir am_liam am_michael am_onyx am_puck am_santa
bf_alice bf_emma bf_isabella bf_lily bm_daniel bm_fable bm_george bm_lewis ef_dora em_alex ff_siwis
hf_alpha hf_beta hm_omega hm_psi if_sara im_nicola jf_alpha jm_kumo pf_dora pm_alex zf_xiaoxiao
zf_xiaoyi zm_yunjian zm_yunxi""".split()

WAKE = ["Hey Jarvis", "Hey, Jarvis", "Hey Jarvis!", "Hey Jarvis?", "Hey Jarvis.", "Hey Jarvis,"]

# What people say right after it (put behind the phrase, so the model hears it go on).
AFTER = """what is the weather like|set an alarm for seven|call my mother|open the camera|read my messages
turn the volume up|how long until dinner|play something quiet|remind me to buy bread|write to Alex
where is my package|start a timer|take a note|find a good restaurant|what is on my calendar
switch off the lights|tell me the news|search for flights to Rome|answer that|stop the music""".replace("\n", "|").split("|")

NAMES = """Harvey Travis Marvin Charlie Jared Jordan James Jason Jasper Jarvey Carlos Garth Davis Jenna Jamie
Jacob Jackie Janice Janet Marcus Martha Arthur Darwin Marlon Harold Harris Morris Doris Boris Curtis Dennis
Lewis Chris Elvis Alvin Calvin Melvin Kevin Gavin Mavis Purvis Avis Clovis Jorge George Georgia Gary Jerry
Jeremy Jill Joe John Josh Justin Julia Siri Alexa Google Computer Portia Cortana Mycroft Sarah Martin Robin
Barbara Carla Darla Marla Charlotte Sharon Karen Lara Mark Clark Stark Parker Barker Carter Porter""".split()
FRAGMENTS = """hey|hey there|hey you|hey, wait|hey, what is this|hey, jar|hey jar of jam|hey, charming|hey, carve it
hey, serve us|hey, nervous|hey, starve us|hey, charge this|hey, garbage|hey, jobless|hey, justice|hey, Java
Jar Jar|jar|jars|java is|Jervis|Jarvis is here|ask Jarvis|this is Jarvis|call Jarvis Cocker|Mister Jarvis
Jarvis said so|I met Jarvis today|did Jarvis call|Jarvis, stop|Jarvis and I|with Jarvis|for Jarvis|Jarvis Street
okay Travis|okay Harvey|hi Harvey|hi Travis|the harvest|harvest is over|they carve this|she serves|he serves us
nervous|purposes|service|services|the service desk|customer service|charter this|chart is|start is|dark is
carve his name|have his|half is|calf is|larva is|marvellous|marvelous|army is|arm is|far is it|car is|hard is
heights are this|they are his|say that is|may jar his|day jar|pay Jarrod|a jar of his|the jar was his
hey Siri|hey Google|okay Google|hello there|hey everybody|hey babe|hey guys|hey man|hey charge it|hey, Jarvis Island
hey, Jarrett|hey, Jarrah|hey Jarvie|hey, Harvest|hey, Marvel is|hey carless|hey artless|hey jaw is|hey joyless
say Travis|stay nervous|play service|weigh jars|hate service|great service|eight jars|late harvest|jay hawk|J R""".replace("\n", "|").split("|")
SENTENCES = """The kids went outside after lunch|I will be there in ten minutes|Can you pass me the salt
We should paint the kitchen this weekend|The train was delayed again|She said the meeting is on Monday
Put the boxes over there please|I do not think that is a good idea|What are we having for dinner
He plays guitar in a small band|Turn left at the next corner|That film was better than the book
My phone is almost out of battery|Let us go for a walk|They moved to the coast last year""".replace("\n", "|").split("|")

# Two sentences of the test set whose words are kept out of training, to see how it does with
# near misses it never heard: "Garvin" and "Charles" are in no list above.
UNHEARD = ("garvin", "charles")


def near_texts():
    out = [f"hey {n}" for n in NAMES] + [f"hey, {n}" for n in NAMES] + FRAGMENTS + SENTENCES
    assert not any(u in t.lower() for t in out for u in UNHEARD)
    assert not any("hey jarvis" in t.lower().replace(",", "") and "island" not in t.lower() for t in out)
    return [t for t in out if "island" not in t.lower()]


def tidy(x, rate):
    x = soxr.resample(np.asarray(x, np.float32), rate, RATE) if rate != RATE else np.asarray(x, np.float32)
    a, b = speech_span(x)
    x = x[a:b]
    return np.rint(16_384 * x / max(1e-6, np.abs(x).max())).astype(np.int16)


def piper_jobs(rng):
    near, jobs = near_texts(), []
    for path, speakers in PIPER:
        each = 3 if len(speakers) > 100 else 12
        for s in speakers:
            who = f"{path.split('/')[-1]}#{s}"
            jobs += [("wake", path, s, who, rng.choice(WAKE)) for _ in range(each)]
            jobs += [("near", path, s, who, rng.choice(near)) for _ in range(each + 4)]
            jobs += [("after", path, s, who, rng.choice(AFTER))]
    return jobs


def run_piper(args):
    path, jobs, cache = args
    import onnxruntime
    from piper import PiperVoice, SynthesisConfig

    onnxruntime.set_seed(SEED)
    rng = random.Random(f"{SEED}-{path}-{jobs[0][2]}")
    model = str(cache / VOICES_REPO.split("/")[-1] / (path + ".onnx"))
    voice = PiperVoice.load(model)
    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = 1
    voice.session = onnxruntime.InferenceSession(model, options, providers=["CPUExecutionProvider"])
    out = []
    for kind, _, speaker, who, text in jobs:
        config = SynthesisConfig(
            speaker_id=speaker,
            length_scale=rng.uniform(0.75, 1.35),
            noise_scale=rng.uniform(0.3, 0.9),
            noise_w_scale=rng.uniform(0.3, 1.0),
        )
        parts = list(voice.synthesize(text, syn_config=config))
        out.append((kind, who, tidy(np.concatenate([p.audio_float_array for p in parts]), parts[0].sample_rate)))
    return out


def kokoro_jobs(rng, n_wake, n_near):
    """Voices and mixtures of two voices of one language group: a mixture is a new speaker."""
    near, jobs = near_texts(), []
    for i in range(n_wake + n_near + 200):
        a = rng.choice(KOKORO_VOICES)
        b = rng.choice([v for v in KOKORO_VOICES if v[1] == a[1]])
        w = 0.0 if rng.random() < 0.25 else rng.uniform(0.2, 0.8)
        kind = "wake" if i < n_wake else "near" if i < n_wake + n_near else "after"
        text = rng.choice({"wake": WAKE, "near": near, "after": AFTER}[kind])
        jobs.append((kind, a, b, round(w, 2), rng.uniform(0.7, 1.35), text))
    return jobs


def run_kokoro(args):
    jobs, cache = args
    import onnxruntime
    from piper.phonemize_espeak import EspeakPhonemizer

    folder = cache / KOKORO_REPO.split("/")[-1]
    vocab = json.loads((folder / "tokenizer.json").read_text())["model"]["vocab"]
    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = 1
    session = onnxruntime.InferenceSession(str(folder / "onnx/model_quantized.onnx"), options, providers=["CPUExecutionProvider"])
    speak = EspeakPhonemizer()
    voices, out = {}, []
    for kind, a, b, w, speed, text in jobs:
        for v in (a, b):
            if v not in voices:
                voices[v] = np.fromfile(folder / f"voices/{v}.bin", np.float32).reshape(-1, 1, 256)
        accent = "en-gb-x-rp" if a[0] == "b" else "en-us"
        phones = "".join("".join(s) for s in speak.phonemize(accent, text)).replace("r", "ɹ")
        ids = [vocab[c] for c in phones if c in vocab]
        style = (1 - w) * voices[a][len(ids)] + w * voices[b][len(ids)]
        feed = {"input_ids": np.array([[0, *ids, 0]], np.int64), "style": style.astype(np.float32), "speed": np.array([speed], np.float32)}
        out.append((kind, f"kokoro#{a}+{b}@{w}", tidy(session.run(None, feed)[0].reshape(-1), 24_000)))
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--cache", type=Path, required=True)
    p.add_argument("--kokoro", type=int, nargs=2, default=(1600, 1000), metavar=("WAKE", "NEAR"))
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    rng = random.Random(SEED)
    for f in ["onnx/model_quantized.onnx", "tokenizer.json"] + [f"voices/{v}.bin" for v in KOKORO_VOICES]:
        fetch(KOKORO_REPO, f, a.cache, repo_type="model")
    piper = piper_jobs(rng)
    batches = []
    for path, _ in PIPER:
        js = [j for j in piper if j[1] == path]
        batches += [("piper", (path, js[i : i + 400], a.cache)) for i in range(0, len(js), 400)]
    kokoro = kokoro_jobs(rng, *a.kokoro)
    batches += [("kokoro", (kokoro[i : i + 100], a.cache)) for i in range(0, len(kokoro), 100)]
    clips = {"wake": [], "near": [], "after": []}
    with mp.get_context("spawn").Pool(os.cpu_count()) as pool:
        work = [pool.apply_async(run_piper if k == "piper" else run_kokoro, (x,)) for k, x in batches]
        for i, w in enumerate(work):
            for kind, who, x in w.get():
                if RATE * 0.25 < len(x) < RATE * 6:
                    clips[kind].append((who, x))
            print(f"{i + 1}/{len(work)} batches", {k: len(v) for k, v in clips.items()}, flush=True)
    for kind, cs in clips.items():
        lengths = np.array([len(x) for _, x in cs])
        np.savez(
            a.out / f"{kind}.npz",
            audio=np.concatenate([x for _, x in cs]),
            offsets=np.concatenate([[0], np.cumsum(lengths)[:-1]]),
            lengths=lengths,
            who=np.array([w for w, _ in cs]),
        )
        print(kind, len(cs), "clips,", len({w for w, _ in cs}), "voices,", round(lengths.sum() / RATE / 60, 1), "minutes")


if __name__ == "__main__":
    main()
