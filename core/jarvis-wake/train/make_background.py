#!/usr/bin/env python3
"""The sounds the wake-word model is trained not to answer to: other people's speech, music,
places and things.

    python make_background.py --out DIR --cache DIR

Writes DIR/speech.npy (read, broadcast and meeting speech) and DIR/noise.npy (music, everyday
sounds, places), 16 kHz 16-bit. All of it is under CC BY, but for a part of People's Speech
that is under CC BY-SA. Only training parts of the collections are used; the test set takes
other parts, and other places of DEMAND.
"""

import argparse
import io
import sys
from pathlib import Path

import numpy as np
import soundfile as sf
import soxr

sys.path.insert(0, str(Path(__file__).parent.parent / "measure"))
from build_set import DEMAND_REPO, LIBRI_REPO, MUSAN_REPO, RATE, REVISIONS, demand_rows, fetch, parquet_audio  # noqa: E402

PEOPLES_REPO = "MLCommons/peoples_speech"
AMI_REPO = "edinburghcstr/ami"
REVISIONS[PEOPLES_REPO] = "f10597c5d3d3a63f8b6827701297c3afdf178272"
REVISIONS[AMI_REPO] = "46f28f2503e2ec48f8867a84eef356c70476beab"

SPEECH = [
    (LIBRI_REPO, "all/train.other.500/0003.parquet"),
    (PEOPLES_REPO, "dirty/train-00000-of-03140.parquet"),
    (PEOPLES_REPO, "clean/train-00001-of-00804.parquet"),
    (AMI_REPO, "sdm/train-00000-of-00027.parquet"),
    # More talk recorded across a room, and more music: what a network trained on the four above
    # still answered to.
    (AMI_REPO, "sdm/train-00005-of-00027.parquet"),
    (AMI_REPO, "sdm/train-00012-of-00027.parquet"),
    (AMI_REPO, "sdm/train-00020-of-00027.parquet"),
    (PEOPLES_REPO, "dirty/train-01000-of-03140.parquet"),
]
# Part 8 is kept for measuring (`../measure/table.py`).
MUSIC = [2, 4, 9]
PLACES = {
    "data/16k-001-000000.parquet": None,
    "data/16k-003-000000.parquet": None,
}


def talk(path):
    """Every utterance whose words do not hold "jarvis", brought to a common level."""
    import pyarrow.parquet as pq

    columns = set(pq.ParquetFile(path).schema_arrow.names)
    text = "text" if "text" in columns else None
    for batch in pq.ParquetFile(path).iter_batches(batch_size=32, columns=["audio"] + ([text] if text else [])):
        for row in batch.to_pylist():
            if text and "jarvis" in (row[text] or "").lower():
                continue
            x, rate = sf.read(io.BytesIO(row["audio"]["bytes"]), dtype="float32", always_2d=True)
            x = x.mean(axis=1)
            x = soxr.resample(x, rate, RATE) if rate != RATE else x
            if len(x) < RATE // 2:
                continue
            yield level(x)


def level(x):
    return np.rint(np.clip(x * (0.08 / max(1e-4, float(np.sqrt(np.mean(x**2))))), -1, 1) * 32767).astype(np.int16)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--cache", type=Path, required=True)
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    parts = []
    for repo, name in SPEECH:
        got = list(talk(fetch(repo, name, a.cache)))
        parts += got
        print(repo, name, round(sum(map(len, got)) / RATE / 3600, 2), "h", flush=True)
    np.random.default_rng(0).shuffle(parts)
    np.save(a.out / "speech.npy", np.concatenate(parts))
    del parts
    noise = [level(x) for x in parquet_audio(fetch(MUSAN_REPO, "noise/train-00001-of-00002.parquet", a.cache)) if len(x) > RATE]
    print("things", round(sum(map(len, noise)) / RATE / 3600, 2), "h", flush=True)
    for name in PLACES:
        f = fetch(DEMAND_REPO, name, a.cache)
        import pyarrow.parquet as pq

        places = sorted({n.split("_")[0] for n in pq.read_table(f, columns=["name"]).column(0).to_pylist()})
        print("places", places, flush=True)
        noise += [level(x) for x in parquet_audio(f, rows=demand_rows(f, places, 12))]
    music = [level(x) for n in MUSIC for x in parquet_audio(fetch(MUSAN_REPO, f"music/train-{n:05}-of-00010.parquet", a.cache))]
    print("music", round(sum(map(len, music)) / RATE / 3600, 2), "h", flush=True)
    np.save(a.out / "noise.npy", np.concatenate(noise + noise + music))


if __name__ == "__main__":
    main()
