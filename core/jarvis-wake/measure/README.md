# "Hey Jarvis": which engine, and how good it is

The task: hear "hey Jarvis" on the phone, all day, without turning anything else that is said into text. This page says what was tried, what came out, and how to repeat it.

**What these numbers are not.** Nearly every "hey Jarvis" in here is said by a synthetic voice, because nobody has published recordings of people saying it. Nobody's own voice is in the test, no iPhone microphone and no battery. Take the comparison between engines as solid and every single figure as a hint.

## Candidates

| Engine | Licence | Size | Result |
|---|---|---|---|
| [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) open-vocabulary spotter, `gigaspeech-3.3M-2024-01-01` | Apache-2.0 | 5 MB int8 | Misses too much: 24 % of clean clips, 32 % near and quiet, 78 % from afar in noise |
| The same, `zh-en-3M-2025-12-20` | Apache-2.0 | 5 MB int8 | Worse on English from afar: 83 % and 86 % |
| [microWakeWord](https://github.com/kahrendt/microWakeWord) `hey_jarvis` v2 | Apache-2.0 | 52 kB | The best ready-made one: 14 % near and quiet, 26 % far with 10 dB of noise, 0.05 false alarms per hour (threshold 0.8) |
| [LiveKit WakeWord 2](https://github.com/livekit/livekit-wakeword) `hey_jarvis` | Apache-2.0 | 7 MB | Not measured: the file is only in a GitHub release that could not be reached from the build machine. `train/export.py` reads the same network, so it can be put in place of ours |
| **The network of LiveKit WakeWord 2, taught "hey Jarvis" here** (`train/`) | Apache-2.0 | 3 MB | Used |
| openWakeWord `hey_jarvis` | non-commercial | | Not usable in a public repository |
| Alkove Spot 1 | | | Not measured |

The sherpa-onnx rows are at a boost of 2 and a threshold of 0.1, its most willing useful setting, on the first six minutes of four development recordings (53 to 56 phrases each) and on 572 clean clips. With stricter settings it misses more.

An open-vocabulary spotter is a tiny speech recogniser that looks for the letters of the phrase. It never saw the phrase as such, and a name like "Jarvis" is exactly what a tiny recogniser gets wrong. A network trained on the one phrase is both smaller and much better.

## The engine

`jarvis-wake` runs that network in plain Rust: 40 mel bands every 10 ms, a step every 80 ms, four Conformer blocks that remember 2.6 s, and a last stage over 1.3 s. The network needs only a few kinds of operation, so the arithmetic is written out in the crate: no dependency, no unsafe code, no allocation while it listens. `reference.py` runs the same weights with the network's own exporter and onnxruntime; `tests/recorded.rs` holds every score against it.

An energy gate in front lets the network rest while a room is quiet or its noise is steady. The half second before a sound is kept, so that no word is cut.

## Two thresholds, two witnesses

From the lower threshold on (0.5) the engine reports the phrase, from the higher one on (0.8) it is sure. After a report the speech recogniser hears the same sound, from 1.6 s before the end of the phrase on:

- **Sure:** the exchange opens at once.
- **Not sure:** it opens only when the recogniser finds the name in the sound too, at most two letters off.

Why not ask the recogniser every time? Measured with a stand-in for Apple's (`parakeet-tdt-0.6b-v2`, 0.6 billion weights), on correct reports of the development half:

| | The name exactly | At most 2 letters off |
|---|---|---|
| near, quiet (112 reports) | 87 % | 93 % |
| far, 10 dB of noise (110 reports) | 48 % | 53 % |
| false reports (119, in 11.5 h without the phrase) | 0 | 0 |

So the text is a perfect filter for false reports and a poor witness for correct ones from across a room. Asking it always would lose half of those; asking it only when the engine itself doubts costs almost nothing.

The sound handed over begins before the phrase also because the request is then recognised better than when it begins with the first word of the request.

## Repeating it

Python 3.13 with `requirements.txt` and about 20 GB of disk. Everything downloaded is pinned to a revision and used here only; the licences are in `../model/NOTICE`.

```
python build_set.py --out SET                                  # the test set
hf download OpenVoiceOS/ww-stream-bench --repo-type dataset \
    --revision fae1377209b9fc083b4a1dad815d58cbea3399e3 --local-dir STREAMS \
    --include "manifest-negatives-en-US.jsonl" "negatives/en-US/**" "negatives/shared/**" \
              "manifest-*jarvis.jsonl" "*jarvis/**"
(cd ../.. && cargo build --release -p jarvis-wake --example measure)
python table.py --set SET --streams STREAMS --work SCORES      # the tables below

python ../train/make_speech.py --out SPEECH --cache CACHE      # training: speech, background, two stages
python ../train/make_background.py --out BACKGROUND --cache CACHE
python ../train/finetune.py --base hey_livekit.onnx --speech SPEECH --background BACKGROUND --out RUN1
python ../train/mine.py --base hey_livekit.onnx --weights RUN1/last.pt --background BACKGROUND --out MINED.npy
python ../train/finetune.py --base hey_livekit.onnx --speech SPEECH --background BACKGROUND \
    --resume RUN1/last.pt --mined MINED.npy --rate 0.6 --steps 2000 --seed 1 --out RUN2
```

`make_fixture.py` makes the two recordings of the crate's tests.
