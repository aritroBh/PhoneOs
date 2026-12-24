#!/usr/bin/env python3
"""Builds the wake-word test set: "Hey Jarvis" said by many synthetic voices, at several
speeds, near and far, in quiet and in noise, and phrases that only sound like it.

    python build_set.py --out DIR [--quick]

Everything is chosen by a fixed seed and every download is pinned to a revision, so two runs
write the same scenes. What is written:

    DIR/streams/<split>-<distance>-<snr>.wav   one long 16 kHz recording per condition
    DIR/streams/<split>-hard.wav               the near-miss phrases, near, in quiet
    DIR/streams/music-<nn>.wav                 three and a half hours of music without the phrase
    DIR/scenes.jsonl                           one line per phrase: which recording, when it
                                               starts and ends, the words, the voice

The voices are split in two halves that share no speaker: `dev` is what thresholds are chosen
on, `test` is what is reported. These are synthetic voices: nobody's real "Hey Jarvis" is in
here, and no phone microphone either.
"""

import argparse
import ctypes
import hashlib
import io
import json
import multiprocessing as mp
import os
import random
import wave
from pathlib import Path

import numpy as np
import soundfile as sf
import soxr
from huggingface_hub import hf_hub_download, snapshot_download
from scipy.signal import fftconvolve

RATE = 16_000
SEED = 20_261_224

# Where everything comes from, each at a fixed revision. Used to measure only: nothing of it is
# in this repository or in the app.
VOICES_REPO = "rhasspy/piper-voices"
ROOMS_REPO = "davidscripka/MIT_environmental_impulse_responses"
DEMAND_REPO = "philgzl/demand"
MUSAN_REPO = "corypaik/musan"
LIBRI_REPO = "openslr/librispeech_asr"
# The model was never trained on this part (`../train/make_background.py` takes others).
MUSIC_PART = "music/train-00008-of-00010.parquet"
REVISIONS = {
    VOICES_REPO: "6f75de497640247e030d7607ac2a5fe335b6f8e9",
    ROOMS_REPO: "b824a1ef2821f112fda0b9cb26e4278c62b425bb",
    DEMAND_REPO: "29f46e613920cc05db198fd4ad7992e874e7f60f",
    MUSAN_REPO: "76f9882cfa4475efe11508ac9aa32722f84ca5b7",
    LIBRI_REPO: "71cacbfb7e2354c4226d01e70d77d5fca3d04ba1",
}

# (path in the voices repository, speakers used in dev, speakers used in test). A voice with one
# speaker is in one split only; a voice with many gives each split its own speakers.
VOICES = [
    ("en/en_US/libritts_r/medium/en_US-libritts_r-medium", range(0, 160, 4), range(400, 560, 4)),
    ("en/en_GB/vctk/medium/en_GB-vctk-medium", range(0, 20), range(40, 80)),
    ("en/en_US/l2arctic/medium/en_US-l2arctic-medium", range(0, 8), range(8, 24)),
    ("en/en_US/arctic/medium/en_US-arctic-medium", range(0, 6), range(6, 18)),
    ("en/en_GB/aru/medium/en_GB-aru-medium", (), range(0, 12)),
    ("en/en_GB/semaine/medium/en_GB-semaine-medium", (), range(0, 4)),
    ("en/en_US/amy/medium/en_US-amy-medium", (0,), ()),
    ("en/en_US/danny/medium/en_US-danny-medium", (0,), ()),
    ("en/en_US/joe/medium/en_US-joe-medium", (0,), ()),
    ("en/en_US/kristin/medium/en_US-kristin-medium", (0,), ()),
    ("en/en_US/lessac/medium/en_US-lessac-medium", (0,), ()),
    ("en/en_US/sam/medium/en_US-sam-medium", (0,), ()),
    ("en/en_GB/alan/medium/en_GB-alan-medium", (0,), ()),
    ("en/en_GB/cori/medium/en_GB-cori-medium", (0,), ()),
    ("en/en_US/bryce/medium/en_US-bryce-medium", (), (0,)),
    ("en/en_US/hfc_female/medium/en_US-hfc_female-medium", (), (0,)),
    ("en/en_US/hfc_male/medium/en_US-hfc_male-medium", (), (0,)),
    ("en/en_US/john/medium/en_US-john-medium", (), (0,)),
    ("en/en_US/kusal/medium/en_US-kusal-medium", (), (0,)),
    ("en/en_US/mike/medium/en_US-mike-medium", (), (0,)),
    ("en/en_US/norman/medium/en_US-norman-medium", (), (0,)),
    ("en/en_US/reza_ibrahim/medium/en_US-reza_ibrahim-medium", (), (0,)),
    ("en/en_US/ryan/medium/en_US-ryan-medium", (), (0,)),
    ("en/en_GB/alba/medium/en_GB-alba-medium", (), (0,)),
    ("en/en_GB/jenny_dioco/medium/en_GB-jenny_dioco-medium", (), (0,)),
    ("en/en_GB/northern_english_male/medium/en_GB-northern_english_male-medium", (), (0,)),
    ("en/en_GB/southern_english_female/medium/en_GB-southern_english_female-medium", (), (0,)),
]

# espeak-ng: a rule-based synthesiser, nothing like Piper's neural voices.
ESPEAK_DEV = ["en-us", "en-us+f2", "gmw/en+m3", "en-gb-scotland"]
ESPEAK_TEST = ["gmw/en", "en-us+m2", "en-us+f4", "en-gb-x-rp", "en-gb-x-gbcwmd+f3", "en-029"]

# The phrase, alone and with the request said in the same breath.
ALONE = ["Hey Jarvis.", "Hey, Jarvis!", "Hey Jarvis?"]
REQUESTS = [
    "Hey Jarvis, what's the weather tomorrow?",
    "Hey Jarvis, set a timer for ten minutes.",
    "Hey Jarvis, open the settings.",
    "Hey Jarvis, send a message to Sam.",
    "Hey Jarvis, stop.",
    "Hey Jarvis, play some music.",
    "Hey Jarvis, turn on dark mode.",
    "Hey Jarvis, add milk to my shopping list.",
]
# The other ways the core's parser accepts, reported apart.
NEAR = ["Hi Jarvis.", "Okay Jarvis.", "Hi Jarvis, what time is it?", "Okay Jarvis, call Anna."]

# What must not wake it. The first group has the name without "hey".
HARD = [
    "I told Jarvis about it yesterday.",
    "Jarvis is a common family name.",
    "My neighbour Mister Jarvis has a dog.",
    "Jarvis.",
    "Hey Harvey.",
    "Hey, Jarrod.",
    "Hey Travis, over here.",
    "Hey Marvin, how are you?",
    "Hey Charles, come in.",
    "Hey Garvin.",
    "The service was very slow.",
    "Travis is late again.",
    "Three jars of honey.",
    "They sell large jars of jam.",
    "Hey, jars of honey!",
    "A harvest festival.",
    "Hey, the service is great.",
    "He drives this car.",
    "They serve us breakfast.",
    "Hey, how is this?",
]

# Recordings of places (DEMAND): a kitchen, a living room, a washing machine; a cafeteria, a
# restaurant, a station.
DEMAND_FILES = {
    "data/16k-000-000000.parquet": ("DKITCHEN", "DLIVING", "DWASHING"),
    "data/16k-002-000000.parquet": ("PCAFETER", "PRESTO", "PSTATION"),
}

# Condition name -> decibels of speech over noise (None: only the microphone's own noise).
SNRS = {"quiet": None, "snr20": 20.0, "snr10": 10.0, "snr5": 5.0, "snr0": 0.0}
# Speech level in dB below full scale: a phone in the hand, and one across the room.
LEVELS = {"near": -26.0, "far": -40.0}
# A phone microphone in a silent room is not digital silence.
FLOOR_DB = -72.0
# Room recordings used: living spaces, by the names in the repository.
ROOMS = ("Bedroom", "LivingRoom", "Office", "Kitchen", "Hallway", "Bathroom", "DiningRoom", "Classroom")


def db(x):
    return 10.0 ** (x / 20.0)


def rms(x):
    return float(np.sqrt(np.mean(np.square(x, dtype=np.float64)))) if len(x) else 0.0


def speech_span(x):
    """First and last sample above 5 % of the peak envelope (10 ms steps)."""
    n = RATE // 100
    env = np.array([rms(x[i : i + n]) for i in range(0, len(x), n)])
    loud = np.nonzero(env > 0.05 * env.max())[0]
    return int(loud[0] * n), int(min(len(x), (loud[-1] + 1) * n))


# ---------------------------------------------------------------------------------------
# Synthesis
# ---------------------------------------------------------------------------------------


def plan(split, quick):
    """Every clean utterance of a split: (engine, voice, speaker, kind, text, speed)."""
    rng = random.Random(f"{SEED}-{split}")
    people = []
    for path, dev, test in VOICES:
        people += [("piper", path, s) for s in (dev if split == "dev" else test)]
    people += [("espeak", v, 0) for v in (ESPEAK_DEV if split == "dev" else ESPEAK_TEST)]
    if quick:
        people = people[:: max(1, len(people) // 24)]
    out = []
    for engine, voice, speaker in people:
        speeds = rng.sample([0.8, 0.9, 1.0, 1.1, 1.25], 4)
        texts = rng.sample(ALONE, 2) + rng.sample(REQUESTS, 2)
        out += [(engine, voice, speaker, "wake", t, s) for t, s in zip(texts, speeds)]
        out.append((engine, voice, speaker, "near", rng.choice(NEAR), rng.choice(speeds)))
        for t in rng.sample(HARD, 5):
            out.append((engine, voice, speaker, "hard", t, rng.choice(speeds)))
    return out


def clip_name(job):
    engine, voice, speaker, kind, text, speed = job
    key = f"{engine}|{voice}|{speaker}|{text}|{speed}"
    return f"{kind}-{hashlib.sha256(key.encode()).hexdigest()[:16]}.wav"


def synthesize_piper(args):
    """All clips of one Piper voice, in a fixed order with a fixed seed (the model draws its
    own noise, so the order matters)."""
    path, jobs, voices_dir, clips = args
    import onnxruntime

    onnxruntime.set_seed(SEED)
    from piper import PiperVoice, SynthesisConfig

    model = str(voices_dir / (path + ".onnx"))
    voice = PiperVoice.load(model)
    # One thread per process: there is a process per core already.
    options = onnxruntime.SessionOptions()
    options.intra_op_num_threads = 1
    voice.session = onnxruntime.InferenceSession(model, options, providers=["CPUExecutionProvider"])
    for job in jobs:
        _, _, speaker, _, text, speed = job
        config = SynthesisConfig(speaker_id=speaker, length_scale=1.0 / speed)
        parts = list(voice.synthesize(text, syn_config=config))
        x = np.concatenate([p.audio_float_array for p in parts]).astype(np.float32)
        write_clip(clips / clip_name(job), x, parts[0].sample_rate)
    return len(jobs)


def synthesize_espeak(args):
    jobs, clips = args
    import espeakng_loader

    lib = ctypes.CDLL(espeakng_loader.get_library_path())
    rate = lib.espeak_Initialize(2, 0, str(espeakng_loader.get_data_path()).encode(), 0)  # 2: synchronous
    assert rate > 0, "espeak-ng did not start"
    got = []
    callback_type = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.POINTER(ctypes.c_short), ctypes.c_int, ctypes.c_void_p)

    @callback_type
    def on_samples(samples, n, _events):
        if samples and n > 0:
            got.append(np.ctypeslib.as_array(samples, shape=(n,)).copy())
        return 0

    lib.espeak_SetSynthCallback(on_samples)
    for job in jobs:
        _, voice, _, _, text, speed = job
        got.clear()
        assert lib.espeak_SetVoiceByName(voice.encode()) == 0, voice
        lib.espeak_SetParameter(1, int(165 * speed), 0)  # 1: words per minute
        data = text.encode()
        lib.espeak_Synth(data, len(data) + 1, 0, 1, 0, 1, None, None)
        lib.espeak_Synchronize()
        write_clip(clips / clip_name(job), np.concatenate(got).astype(np.float32) / 32768.0, rate)
    return len(jobs)


def write_clip(path, x, rate):
    if rate != RATE:
        x = soxr.resample(x, rate, RATE)
    a, b = speech_span(x)
    x = x[a:b]
    x = 0.5 * x / max(1e-9, float(np.abs(x).max()))
    sf.write(path, x, RATE, subtype="PCM_16")


# ---------------------------------------------------------------------------------------
# Rooms and noise
# ---------------------------------------------------------------------------------------


def fetch(repo, name, cache, repo_type="dataset"):
    """One file of a repository, from the cache when it is there."""
    folder = cache / repo.split("/")[-1]
    if not (folder / name).exists():
        hf_hub_download(repo, name, repo_type=repo_type, local_dir=folder, revision=REVISIONS[repo])
    return folder / name


def parquet_audio(path, limit=None, rows=None):
    """The audio of a parquet file, 16 kHz mono, one array per row (only the numbers in `rows`,
    when given)."""
    import pyarrow.parquet as pq

    at = n = 0
    for batch in pq.ParquetFile(path).iter_batches(batch_size=16, columns=["audio"]):
        for row in batch.column(0):
            at += 1
            if rows is not None and at - 1 not in rows:
                continue
            row = row.as_py()
            data = row["bytes"] if isinstance(row, dict) else row
            x, rate = sf.read(io.BytesIO(data), dtype="float32", always_2d=True)
            x = x.mean(axis=1)
            yield soxr.resample(x, rate, RATE) if rate != RATE else x
            n += 1
            if limit and n >= limit:
                return


def demand_rows(path, places, each):
    """Row numbers of `each` segments of every place, spread over its recording."""
    import pyarrow.parquet as pq

    by_place = {}
    for i, name in enumerate(pq.read_table(path, columns=["name"]).column(0).to_pylist()):
        by_place.setdefault(name.split("_")[0], []).append(i)
    return {i for p in places for i in by_place[p][:: max(1, len(by_place[p]) // each)][:each]}


def load_rooms(cache):
    d = cache / ROOMS_REPO.split("/")[-1]
    if len(list((d / "16khz").glob("*.wav"))) < 270:  # the whole survey
        snapshot_download(
            ROOMS_REPO, repo_type="dataset", local_dir=d, allow_patterns=["16khz/*.wav"], revision=REVISIONS[ROOMS_REPO]
        )
    rooms = []
    for f in sorted((d / "16khz").glob("*.wav")):
        if any(r in f.name for r in ROOMS):
            h, rate = sf.read(f, dtype="float32")
            assert rate == RATE
            h = h[np.argmax(np.abs(h)) :]  # from the direct sound on
            rooms.append((f.stem, h / np.sqrt(np.sum(h**2))))
    return rooms


def load_noise(cache, quick):
    """name -> long arrays: places (DEMAND, `household`), music (MUSAN), people talking
    (LibriSpeech readers)."""
    beds = {"household": [], "music": [], "talking": []}
    for name, places in DEMAND_FILES.items():
        f = fetch(DEMAND_REPO, name, cache)
        beds["household"] += parquet_audio(f, rows=demand_rows(f, places, 4 if quick else 16))
    beds["music"] = list(parquet_audio(fetch(MUSAN_REPO, MUSIC_PART, cache), 6 if quick else 30))
    talk = list(parquet_audio(fetch(LIBRI_REPO, "all/validation.clean/0000.parquet", cache), 60 if quick else 300))
    beds["talking"] = [np.concatenate(talk[i : i + 10]) for i in range(0, len(talk), 10)]
    return beds


def place(speech, room, distance):
    """The voice in a room. Near: the direct sound with the room 10 dB down. Far: the room as
    recorded (about 1.5 m) with its reverberation 6 dB up, as three times the distance has."""
    direct = np.zeros_like(room)
    n = RATE // 200  # 5 ms of direct sound
    direct[:n] = room[:n]
    tail = room - direct
    h = direct + tail * (db(-10.0) if distance == "near" else db(6.0))
    return fftconvolve(speech, h).astype(np.float32)


def build_stream(split, distance, snr_name, jobs, clips, rooms, beds, out):
    """One recording: a continuous background with the phrases said in it, 1.5 to 3.5 s apart."""
    rng = random.Random(f"{SEED}-{split}-{distance}-{snr_name}")
    nprng = np.random.default_rng(int(hashlib.sha256(f"{SEED}-{split}-{distance}-{snr_name}".encode()).hexdigest()[:8], 16))
    snr = SNRS[snr_name]
    pieces, scenes, at = [], [], 0
    kinds = sorted(beds)
    for i, job in enumerate(jobs):
        if i % 6 == 0:  # the background changes every six phrases
            kind = kinds[(i // 6) % len(kinds)]
            bed = rng.choice(beds[kind])
            bed_at = rng.randrange(max(1, len(bed) // 2))
        x, _ = sf.read(clips / clip_name(job), dtype="float32")
        room_name, room = rng.choice(rooms)
        wet = place(x, room, distance)
        level = LEVELS[distance] + rng.uniform(-4.0, 4.0)
        wet *= db(level) / max(1e-9, rms(wet[: len(x)]))
        lead, tail = int(rng.uniform(1.5, 3.5) * RATE), RATE
        scene = np.zeros(lead + len(wet) + tail, np.float32)
        scene[lead : lead + len(wet)] = wet
        if snr is not None:
            noise = np.take(bed, np.arange(bed_at, bed_at + len(scene)), mode="wrap")
            bed_at += len(scene)
            noise = noise * (db(level - snr) / max(1e-9, rms(noise[lead : lead + len(x)])))
            # A pause in music or talk must not turn into a roar when it is scaled up.
            scene = scene + np.clip(noise, -0.9, 0.9)
        scene = scene + nprng.normal(0.0, db(FLOOR_DB), len(scene)).astype(np.float32)
        engine, voice, speaker, kind_, text, speed = job
        scenes.append(
            {
                "stream": f"{split}-{distance}-{snr_name}",
                "split": split,
                "distance": distance,
                "snr": snr_name,
                "bed": kind if snr is not None else "none",
                "kind": kind_,
                "text": text,
                "voice": voice.split("/")[-1],
                "speaker": speaker,
                "speed": speed,
                "room": room_name,
                "start": round((at + lead) / RATE, 3),
                "end": round((at + lead + len(x)) / RATE, 3),
            }
        )
        pieces.append(scene)
        at += len(scene)
    write_stream(out / "streams" / f"{split}-{distance}-{snr_name}.wav", np.concatenate(pieces))
    return scenes


def write_music(cache, out, quick):
    """Half-hour recordings of music as it is, for false alarms."""
    x = np.concatenate(list(parquet_audio(fetch(MUSAN_REPO, MUSIC_PART, cache), 6 if quick else None)))
    half_hour = 30 * 60 * RATE
    for i, at in enumerate(range(0, len(x), half_hour)):
        write_stream(out / "streams" / f"music-{i:02}.wav", x[at : at + half_hour])


def write_stream(path, x):
    x = np.clip(np.rint(x * 32767.0), -32768, 32767).astype("<i2")
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(x.tobytes())


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--cache", type=Path, help="where downloads go (default: OUT/cache)")
    p.add_argument("--quick", action="store_true", help="a small set, to try the scripts")
    a = p.parse_args()
    cache = a.cache or a.out / "cache"
    clips = a.out / "clips"
    for d in (a.out / "streams", a.out / "hard" / "streams", clips, cache):
        d.mkdir(parents=True, exist_ok=True)

    jobs = {split: plan(split, a.quick) for split in ("dev", "test")}
    todo = [j for js in jobs.values() for j in js if not (clips / clip_name(j)).exists()]
    by_voice = {}
    for j in todo:
        by_voice.setdefault((j[0], j[1]), []).append(j)
    voices_dir = cache / VOICES_REPO.split("/")[-1]
    piper = [(v, js, voices_dir, clips) for (e, v), js in by_voice.items() if e == "piper"]
    for v, *_ in piper:
        for ext in (".onnx", ".onnx.json"):
            fetch(VOICES_REPO, v + ext, cache, repo_type="model")
    with mp.get_context("spawn").Pool(os.cpu_count()) as pool:
        n = sum(pool.imap_unordered(synthesize_piper, piper))
        espeak = [j for (e, _), js in by_voice.items() if e == "espeak" for j in js]
        if espeak:
            n += pool.apply(synthesize_espeak, ((espeak, clips),))
    print(f"{n} clips synthesised, {sum(map(len, jobs.values())) - n} kept from before")

    rooms, beds = load_rooms(cache), load_noise(cache, a.quick)
    print(f"{len(rooms)} rooms; background minutes:", {k: round(sum(map(len, v)) / RATE / 60) for k, v in beds.items()})
    scenes = []
    for split, js in jobs.items():
        said = [j for j in js if j[3] in ("wake", "near")]
        for distance in LEVELS:
            for snr in SNRS:
                scenes += build_stream(split, distance, snr, said, clips, rooms, beds, a.out)
        hard = [j for j in js if j[3] == "hard"]
        got = build_stream(split, "near", "quiet", hard, clips, rooms, beds, a.out / "hard")
        for s in got:
            s["stream"] = f"{split}-hard"
        (a.out / "hard" / "streams" / f"{split}-near-quiet.wav").rename(a.out / "streams" / f"{split}-hard.wav")
        scenes += got
    write_music(cache, a.out, a.quick)
    with open(a.out / "scenes.jsonl", "w") as f:
        for s in scenes:
            f.write(json.dumps(s) + "\n")
    hours = sum(sf.info(w).duration for w in (a.out / "streams").glob("*.wav")) / 3600
    print(f"{len(scenes)} scenes, {hours:.2f} h of audio in {a.out / 'streams'}")


if __name__ == "__main__":
    main()
