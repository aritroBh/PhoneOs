# "Hey Jarvis": which engine, and how good it is

The task: hear "hey Jarvis" on the phone, all day, without turning anything else that is said into text. This page says what was tried, what came out, and how to repeat it.

**What these numbers are not.** Nearly every "hey Jarvis" in here is said by a synthetic voice, because nobody has published recordings of people saying it, and most of these voices are of the kind the network was trained on (Piper), though none of the same speakers. Nobody's own voice is in the test, no iPhone microphone and no battery. Take the comparison between engines as solid and every single figure as a hint.

## What it does

Of the phrases said by voices, in rooms and over noise that no choice was made on (572 in each of the first ten rows), how many are missed, in percent, from which score on:

| | 0.35 | **0.5 reported** | 0.65 | **0.8 sure** | 0.9 | microWakeWord |
|---|---|---|---|---|---|---|
| near, quiet | 0.7 | **1.2** | 2.1 | **3.0** | 6.5 | 13.5 |
| near, 20 dB above the noise | 0.7 | **1.0** | 1.9 | **3.5** | 8.4 | 14.0 |
| near, 10 dB | 0.5 | **1.2** | 2.4 | **5.8** | 17.0 | 18.7 |
| near, 5 dB | 1.2 | **1.7** | 2.8 | **8.0** | 25.3 | 31.6 |
| near, 0 dB | 1.0 | **2.8** | 6.5 | **16.3** | 39.3 | 42.7 |
| far, quiet | 0.3 | **1.2** | 2.1 | **3.7** | 11.0 | 13.8 |
| far, 20 dB | 0.3 | **1.2** | 2.4 | **5.4** | 15.2 | 16.4 |
| far, 10 dB | 2.1 | **3.1** | 6.1 | **10.8** | 27.1 | 26.4 |
| far, 5 dB | 1.9 | **4.4** | 7.0 | **16.4** | 40.0 | 39.5 |
| far, 0 dB | 5.4 | **7.9** | 13.5 | **26.4** | 52.6 | 54.9 |
| public recording, 400 clips | 0.0 | **0.2** | 0.5 | **1.0** | 5.8 | 11.8 |
| another public one, 400 clips | 0.0 | **0.2** | 0.2 | **0.8** | 2.8 | 10.8 |
| **false alarms per hour** (how many) | 6.59 (76) | **1.82 (21)** | 0.69 (8) | **0.09 (1)** | 0 | 0.05 (1) |

"Near" is the direct voice with the room 10 dB down, "far" about four and a half metres. Behind the last row are 11.5 hours without the phrase; microWakeWord heard 20. In them somebody talks, sings or plays all the time, which no day does:

| False alarms per hour | 0.35 | 0.5 | 0.65 | 0.8 | 0.9 | hours |
|---|---|---|---|---|---|---|
| books read aloud | 7.00 | 3.33 | 1.67 | 0.33 | 0 | 3.0 |
| conversation | 13.50 | 3.50 | 1.00 | 0 | 0 | 2.0 |
| radio and television | 4.00 | 0.50 | 0 | 0 | 0 | 2.0 |
| speech in other languages | 2.00 | 1.00 | 1.00 | 0 | 0 | 1.0 |
| music | 14.00 | 2.00 | 0 | 0 | 0 | 1.0 |
| music, none of it used in training | 0.65 | 0 | 0 | 0 | 0 | 1.5 |
| everyday sounds | 3.00 | 0 | 0 | 0 | 0 | 1.0 |

What only sounds like it, near and in quiet, in percent of the times it was said (23 to 47 each; "Okay Jarvis" and "Hi Jarvis" 1,430 together, in all conditions):

| | 0.35 | 0.5 | 0.65 | 0.8 | 0.9 |
|---|---|---|---|---|---|
| "Okay Jarvis" | 82 | 73 | 58 | 37 | 14 |
| "Hi Jarvis" | 71 | 57 | 41 | 22 | 3 |
| "Jarvis" alone | 58 | 36 | 12 | 0 | 0 |
| the same, 384 people on a public recording | 65 | 45 | 27 | 9 | 2 |
| "Hey Garvin" | 27 | 20 | 7 | 2 | 2 |
| "Hey, jars of honey!" | 26 | 17 | 0 | 0 | 0 |
| "Hey Travis, over here" | 18 | 15 | 12 | 6 | 0 |
| "I told Jarvis about it yesterday" | 3 | 3 | 0 | 0 | 0 |

Never, from 0.35 on: "Hey Harvey", "Hey, Jarrod", "Hey Marvin, how are you?", "Hey Charles, come in", "Hey, the service is great", "The service was very slow", "They serve us breakfast", "Travis is late again", "Three jars of honey", "They sell large jars of jam", "He drives this car", "A harvest festival", "Hey, how is this?", "Jarvis is a common family name", "My neighbour Mister Jarvis has a dog".

## Candidates

| Engine | Licence | Size | Result |
|---|---|---|---|
| [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) open-vocabulary spotter, `gigaspeech-3.3M-2024-01-01` | Apache-2.0 | 5 MB int8 | Misses too much: 24 % of clean clips, 32 % near and quiet, 78 % from afar in noise |
| The same, `zh-en-3M-2025-12-20` | Apache-2.0 | 5 MB int8 | Worse on English from afar: 83 % and 86 % |
| [microWakeWord](https://github.com/kahrendt/microWakeWord) `hey_jarvis` v2 | Apache-2.0 | 52 kB | The best ready-made one; at a threshold of 0.8 in the first table |
| [LiveKit WakeWord 2](https://github.com/livekit/livekit-wakeword) `hey_jarvis` | Apache-2.0 | 7 MB | Not measured: the file is only in a GitHub release that could not be reached from the build machine. `train/export.py` reads the same network, so it can be put in place of ours |
| **The network of LiveKit WakeWord 2, taught "hey Jarvis" here** (`train/`) | Apache-2.0 | 3 MB | Used |
| openWakeWord `hey_jarvis` | non-commercial | | Not usable in a public repository |
| Alkove Spot 1 | | | Not measured |

The sherpa-onnx rows are at a boost of 2 and a threshold of 0.1, on the first six minutes of four development recordings (53 to 56 phrases each) and on 572 clean clips. Neither had a false alarm there in 10 hours without the phrase, so what counts is what they miss; the first one still misses 28 % near and quiet and 75 % from afar in noise at a boost of 3 and a threshold of 0.05.

An open-vocabulary spotter is a tiny speech recogniser that looks for the letters of the phrase. It never saw the phrase as such, and a name like "Jarvis" is exactly what a tiny recogniser gets wrong. A network trained on the one phrase is both smaller and much better.

## The engine

`jarvis-wake` runs that network in plain Rust: 40 mel bands every 10 ms, a step every 80 ms, four Conformer blocks that remember 2.6 s, and a last stage over 1.3 s. The network needs only a few kinds of operation, so the arithmetic is written out in the crate: no dependency, no unsafe code, no allocation while it listens.

**The same numbers as the network's own tools.** `reference.py` runs the same weights with the network's own exporter and onnxruntime. Over ten minutes of each recording of the test set and of music (3.8 hours, 172,500 scores between 0 and 1) the largest difference is 0.0035 and the average one 0.00005. Nearly all of it comes from the weights, which are stored here with 16 bits instead of 32: with the reference's rounded the same way, over 20 minutes, the largest is 0.0001. The 40 values the network hears every 10 ms were compared on their own too: 1,920 of them, between -1.5 and 1.8, differ by 0.0002 at most (a test of `src/mel.rs`). `tests/recorded.rs` holds every score of its two recordings to within 0.004.

**The energy gate** in front lets the network rest while a room is quiet or its noise is steady. The half second before a sound is kept, so that no word is cut, and the network goes on from the room it heard last.

- It loses nothing: near and quiet 1.2 % of the phrases are missed with it and 1.2 % without, far and quiet 1.2 % and 1.2 %, in every noise the same within one point.
- It saves nearly everything in an empty room (less than 2 % of ten quiet minutes is computed), 42 % in a quiet room where somebody speaks every four seconds, 6 % over everyday sounds, and nothing while somebody talks or music plays.

**What it costs**, on one thread of an Intel Xeon at 2.3 GHz, a server's processor:

- 0.7 % of its time while somebody talks (7.5 thousandths of a second for a second of sound), nothing in a quiet room.
- 6.8 MB of memory from the start on and no more later, however long it listens.

An iPhone was not measured. Its fast cores do the same work in roughly a third of the time, its economical ones in about the same, so 0.3 to 1 % of one core is an estimate. The microphone that has to be on for it probably costs more; only the phone can say (`docs/spikes/S4-wake-word.md`).

## Two thresholds, two witnesses

From the lower threshold on (0.5) the engine reports the phrase; when its score reaches the higher one (0.8) within a quarter of a second, it is sure. Then the speech recogniser takes over:

- **Sure:** the exchange opens at once, and the recogniser hears what follows the phrase.
- **Not sure:** the recogniser hears the phrase again, from 1.6 s before its end on. The exchange opens only when it finds the name there too, at most two letters off.

`witness.py` measures both with a stand-in for Apple's recogniser (`parakeet-tdt-0.6b-v2`, 0.6 billion weights). On the development half:

| | reports | the name exactly | at most 2 letters off | the request word for word, when the sound begins at the end of the phrase | with the phrase in front |
|---|---|---|---|---|---|
| near, quiet | 344 | 87 % | 94 % | 80 % | 70 % |
| near, 10 dB of noise | 342 | 59 % | 63 % | 56 % | 47 % |
| far, quiet | 342 | 77 % | 85 % | 64 % | 49 % |
| far, 10 dB of noise | 339 | 42 % | 49 % | 39 % | 29 % |
| false reports, 10 hours | 25 | 0 | 0 | | |

So the text sorts out every false report here, and is a poor witness for correct ones from across a room or over noise. Asking it every time would lose up to half of them; that is why the engine is believed alone when it is sure. And the phrase in front of a request makes the recogniser hear the request worse, so it is there only when it is needed. A tenth of a second too early already costs a few of the requests.

What comes out in the end, on the test half, in percent of the phrases:

| | not reported | reported, not confirmed | **opened** | of them sure |
|---|---|---|---|---|
| near, quiet | 1.2 | 1.6 | **97.2** | 96.0 |
| near, 20 dB | 1.0 | 1.6 | **97.4** | 95.6 |
| near, 10 dB | 1.2 | 3.7 | **95.1** | 92.7 |
| near, 5 dB | 1.7 | 6.6 | **91.6** | 90.6 |
| near, 0 dB | 2.8 | 16.1 | **81.1** | 79.9 |
| far, quiet | 1.2 | 1.7 | **97.0** | 95.8 |
| far, 20 dB | 1.2 | 3.8 | **94.9** | 92.7 |
| far, 10 dB | 3.1 | 7.7 | **89.2** | 88.1 |
| far, 5 dB | 4.4 | 14.5 | **81.1** | 79.9 |
| far, 0 dB | 7.9 | 22.4 | **69.8** | 68.2 |

In 10 hours without the phrase one of 21 false reports was sure and opened an exchange; none of the others was confirmed.

The thresholds were chosen on the other half of the recordings (`table.py --half dev`): the lower one where the network misses about as little as it ever does (2.1 % on average) and makes about two false reports in an hour of talk, each of which costs four seconds of recogniser and nothing else; the higher one where 12 hours had one false alarm, because what somebody says after a false opening becomes a task.

## Repeating it

Python 3.13 with `requirements.txt` and about 20 GB of disk. Everything downloaded is pinned to a revision and used here only; the licences are in `../model/NOTICE`.

```
python build_set.py --out SET                                  # the test set
hf download OpenVoiceOS/ww-stream-bench --repo-type dataset \
    --revision fae1377209b9fc083b4a1dad815d58cbea3399e3 --local-dir STREAMS \
    --include "manifest-negatives-en-US.jsonl" "negatives/en-US/**" "negatives/shared/**" \
              "manifest-*jarvis.jsonl" "*jarvis/**"
(cd ../.. && cargo build --release -p jarvis-wake --example measure)
python table.py --set SET --streams STREAMS --work SCORES --thresholds 0.35,0.5,0.65,0.8,0.9
python witness.py --set SET --streams STREAMS --work SCORES --cache CACHE
python reference.py --base hey_livekit.onnx --weights RUN2/last.pt --scale 0.3988 --seconds 600 \
    --engine ../../target/release/examples/measure --out REFERENCE SET/streams/*.wav

python ../train/make_speech.py --out SPEECH --cache CACHE      # training: speech, background, two stages
python ../train/make_background.py --out BACKGROUND --cache CACHE
python ../train/finetune.py --base hey_livekit.onnx --speech SPEECH --background BACKGROUND --out RUN1
python ../train/mine.py --base hey_livekit.onnx --weights RUN1/last.pt --background BACKGROUND --above 0.15 --out MINED.npy
python ../train/finetune.py --base hey_livekit.onnx --speech SPEECH --background BACKGROUND \
    --resume RUN1/last.pt --mined MINED.npy --rate 0.6 --steps 2000 --seed 1 --out RUN2
python ../train/export.py --base hey_livekit.onnx --weights RUN2/last.pt --scale 0.3988 \
    --default 0.5 --strict 0.8 --out ../model/hey-jarvis.wake
```

`--scale` spreads the network's own scores, which are nearly all close to 0 or 1: its 0.97 becomes 0.8. `make_fixture.py` makes the two recordings of the crate's tests, and `reference.py`, with `--features`, the numbers they are held against. A graphics chip is not needed: the two stages took about an hour and a half on four processors.
