#!/usr/bin/env python3
"""Makes the two short recordings of the crate's own tests (`tests/sound/`).

    python make_fixture.py --cache DIR --speech LIBRISPEECH.parquet --out ../tests/sound

`said.wav` holds the wake phrase three times: near, far, and near in noise. `not-said.wav`
holds phrases that sound like it, the name in a sentence, and somebody reading a book. The
rooms are computed and the noise is drawn, so the only recording of others in here is one
sentence of LibriSpeech (CC BY 4.0); the synthetic speakers are Piper's LibriTTS-R and VCTK
voices (CC BY 4.0), speakers of the test half. `scenes.json` says what is said when.
"""

import argparse
import io
import json
import sys
from pathlib import Path

import numpy as np
import soundfile as sf
import soxr
from build_set import RATE, REVISIONS, SEED, VOICES_REPO, db, rms, speech_span, write_stream
from huggingface_hub import snapshot_download
from scipy.signal import fftconvolve

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "train"))
LIBRITTS = "en/en_US/libritts_r/medium/en_US-libritts_r-medium"
VCTK = "en/en_GB/vctk/medium/en_GB-vctk-medium"

# The phrase and the request are spoken on their own and put 60 ms apart, so that the end of the
# phrase is known exactly: a request in the same breath.
SAID = [
    (LIBRITTS, 412, 1.0, "Hey Jarvis,", "set a timer for ten minutes.", "near", None),
    (VCTK, 52, 0.9, "Hey Jarvis!", None, "far", None),
    (LIBRITTS, 488, 1.1, "Hey Jarvis,", "what's the weather tomorrow?", "near", 10.0),
]
NOT_SAID = [
    (LIBRITTS, 436, 1.0, "Hey Travis,", "over here."),
    (VCTK, 61, 1.0, "The service was very slow.", None),
    (LIBRITTS, 512, 1.0, "I told Jarvis about it yesterday.", None),
]


def speaker(voices_dir, path, cache={}):
    from piper import PiperVoice

    if path not in cache:
        cache[path] = PiperVoice.load(str(voices_dir / (path + ".onnx")))
    return cache[path]


def say(voices_dir, path, who, speed, text):
    from piper import SynthesisConfig

    voice = speaker(voices_dir, path)
    parts = list(voice.synthesize(text, syn_config=SynthesisConfig(speaker_id=who, length_scale=1.0 / speed)))
    x = np.concatenate([p.audio_float_array for p in parts]).astype(np.float32)
    x = soxr.resample(x, parts[0].sample_rate, RATE, quality="VHQ").astype(np.float32)
    a, b = speech_span(x)
    return x[a:b]


def main():
    from finetune import shoebox_rooms

    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--cache", type=Path, required=True)
    p.add_argument("--speech", type=Path, required=True, help="a parquet file of LibriSpeech validation.clean")
    p.add_argument("--out", type=Path, default=Path(__file__).resolve().parent.parent / "tests/sound")
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    files = [f"{v}.{e}" for v in (LIBRITTS, VCTK) for e in ("onnx", "onnx.json")]
    voices = a.cache / "piper-voices"
    if not all((voices / f).exists() for f in files):
        snapshot_download(VOICES_REPO, revision=REVISIONS[VOICES_REPO], allow_patterns=files, local_dir=voices)
    import onnxruntime

    onnxruntime.set_seed(SEED)
    rng = np.random.default_rng(SEED)
    rooms = shoebox_rooms(8, SEED)

    def room(x, i, distance):
        h = rooms[i].copy()
        h[80:] *= 0.3 if distance == "near" else 2.0
        y = fftconvolve(x, h).astype(np.float32)
        return y * db(-26.0 if distance == "near" else -40.0) / rms(y[: len(x)])

    def pause(seconds):
        return np.zeros(int(seconds * RATE), np.float32)

    def finish(name, parts, noise_at=()):
        x = np.concatenate(parts)
        x = x + rng.normal(0.0, db(-66.0), len(x)).astype(np.float32)
        for at, length, level in noise_at:
            # Noise with less high tones, as a fan or a road has, fading in and out.
            n = fftconvolve(rng.normal(0.0, 1.0, length), 0.97 ** np.arange(200), mode="same")
            fade = np.minimum(1.0, np.minimum(np.arange(length), np.arange(length)[::-1]) / 1600.0)
            x[at : at + length] += (n / rms(n) * level * fade).astype(np.float32)
        write_stream(a.out / name, x)
        return len(x)

    scenes, parts, at, noises = [], [pause(1.5)], int(1.5 * RATE), []
    for i, (voice, who, speed, phrase, request, distance, snr) in enumerate(SAID):
        said = say(voices, voice, who, speed, phrase)
        phrase_end = len(said)
        if request:
            said = np.concatenate([said, pause(0.06), say(voices, voice, who, speed, request)])
        y = room(said, i, distance)
        if snr:
            noises.append((at - 8000, len(y) + 16000, rms(y[: len(said)]) * db(-snr)))
        scenes.append({"file": "said.wav", "text": " ".join(filter(None, (phrase, request))), "start": round(at / RATE, 3),
                       "phrase_end": round((at + phrase_end) / RATE, 3), "end": round((at + len(said)) / RATE, 3), "wake": True})
        parts += [y, pause(1.5)]
        at += len(y) + int(1.5 * RATE)
    finish("said.wav", parts, noises)

    parts, at = [pause(1.5)], int(1.5 * RATE)
    for i, (voice, who, speed, first, rest) in enumerate(NOT_SAID):
        text = " ".join(filter(None, (first, rest)))
        said = say(voices, voice, who, speed, text)
        y = room(said, i + 4, "near")
        scenes.append({"file": "not-said.wav", "text": text, "start": round(at / RATE, 3), "end": round((at + len(said)) / RATE, 3), "wake": False})
        parts += [y, pause(0.7)]
        at += len(y) + int(0.7 * RATE)
    import pyarrow.parquet as pq

    # The first sentence of four to six seconds.
    for batch in pq.ParquetFile(a.speech).iter_batches(batch_size=16, columns=["audio", "text", "id"]):
        rows = [(sf.read(io.BytesIO(r["audio"]["bytes"]), dtype="float32")[0], r["text"], r["id"]) for r in batch.to_pylist()]
        rows = [r for r in rows if 4.0 <= len(r[0]) / RATE <= 6.0]
        if rows:
            break
    x, text, name = rows[0]
    x = x * db(-26.0) / rms(x)
    scenes.append({"file": "not-said.wav", "text": text.capitalize() + ".", "start": round(at / RATE, 3), "end": round((at + len(x)) / RATE, 3),
                   "wake": False, "source": f"LibriSpeech {name}"})
    parts += [x, pause(0.5)]
    finish("not-said.wav", parts)
    (a.out / "scenes.json").write_text(json.dumps(scenes, indent=1) + "\n")
    print(json.dumps(scenes, indent=1))


if __name__ == "__main__":
    main()
