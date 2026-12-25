# Fuzzing the core

Everything that reaches the core from outside is somebody else's choice: the screen, the
model's reply, a file, a paired device, a voice. The checks here feed it all of these,
broken and valid, and panic when something that must hold for every input does not. They run
under libFuzzer, and without it.

This crate is not part of the core's workspace: the core's pinned toolchain, lock file and
gates never see it. `rust-toolchain.toml` here names the nightly toolchain that `cargo fuzz`
needs; it installs itself. Install the driver once with
`cargo install cargo-fuzz --version 0.13.2 --locked`.

## Run

```
core/fuzz/run.sh                    every target for a minute, one per processor at a time
core/fuzz/run.sh 600 screen reply   these two for ten minutes
```

It prints how many inputs each target tried, and fails when one of them found something. The
`fuzz` workflow does the same on Linux once a week and by hand.

| Target | Input | What must hold |
|---|---|---|
| `screen` | a tree built from the bytes, or a captured iOS tree with random changes | the listing, the rendering, the digests, tap points and cover marks keep their rules; the gate's question fits and says nothing secret |
| `screen_json` | a tree as JSON | the same, and a stored screen reads back the same |
| `reply` | a reply from the JSON schema, from the grammar, damaged, or any text | what the schema and the grammar allow is accepted and means the same; the rest never panics |
| `stored` | memory, skills, workflows and settings: whole, cut, doubled, newer | read or refused; what was read is stable; what the recorder learned is found by the same request before and after a restart, types what the owner wrote, and holds nothing secret |
| `backup` | a backup file a stranger made: frame, list and parts, whole, damaged and lying, behind right checksums | refused, or it only adds checked things that are switched off; the same file twice changes nothing; what the phone then writes comes back whole; a changed byte or another passphrase opens nothing |
| `remote` | a hub, two paired devices and strangers | a device never answers what only the phone may answer, and sees only what it may |
| `runner` | the runner's messages and a channel whose bytes are damaged on the way | what arrives is what was sent, or nothing |
| `viewer` | the live view's timelines and deltas | bounds, one resync per break, two readers of one stream agree |
| `voice` | transcripts and whole voice sessions | no spoken approval, nothing on a locked phone, no answer read aloud there |
| `wake` | any sound in any pieces, and model files with odd numbers in them | no panic; the same sound gives the same detections however it is cut |
| `words` | labels, card numbers and links in every disguise | nothing invisible gets through; a disguised risky word is still asked |
| `gate` | a screen, and the same screen with something added | what was asked or refused never becomes free |
| `session` | a whole task: random screens, replies, faults and answers | it ends; nothing risky without a fresh approval on the phone; nothing of a secure field, the lock screen, a denied app or Jarvis itself in any effect, prompt, file or in the Live view; prompts that go on from each other add up to the screen in front, and lead to what whole prompts lead to; the same events give the same effects |
| `phone` | one to three tasks on the simulator's phones, whose apps react | nothing is sent, bought, called or deleted more often than the owner agreed to; a denied app is never touched; a typed password is nowhere; what was learned does nothing unasked in the next task |
| `ffi` | sessions through the bridge, and its functions with any text | no panic, also none that the bridge would catch |
| `bridge` | the objects the app holds (skills, workflows and a run, the Live view, both sides of remote control and of the runner's channel), called in any order | no panic; what crosses the bridge is the same on the other side; a refused event changes nothing; every number can be drawn; a device that watches sees the phone's view |

## The engine that runs model files

`llm/` holds the targets for `core/jarvis-llm` with llama.cpp in it, compiled with the
address and the undefined-behaviour sanitizer: the only part of the core with code that is not
safe by itself. It is a crate of its own because llama.cpp takes minutes to compile.

```
core/fuzz/llm/run.sh 300            every target for five minutes (needs clang, cmake, libclang)
```

| Target | Input | What must hold |
|---|---|---|
| `open` | a model file whose header is damaged anywhere | refused or used, no memory error, the process lives |
| `header` | the header with a few values changed, the rest valid | the same |
| `words` | any text through the vocabularies of the models the app offers | the prompt has the template's control tokens and no other, and spells exactly the text |
| `grammar` | any text as a grammar, then replies that follow it | refused or followed |
| `reply` | whole requests: texts, grammar, temperature, length | the reply keeps to its limits and holds no control token |

`models.py` fetches the models (50 MB, pinned and checked) and makes the small one whose
header is damaged. A changed sanitizer flag in `run.sh` takes effect after
`cargo clean -p llama-cpp-sys-2`.

## When something fails

The input is kept in `artifacts/<target>/`. These tools need no fuzzer (build them with
`cargo build --release --no-default-features --features tools`):

```
target/release/soak session artifacts/session/crash-…           run it again
target/release/soak session shrink artifacts/session/crash-…    make it as small as possible
TRACE=1 target/release/soak session FILE                         every event and effect of it (`voice` too)
```

Fix the core, not the check: a check is only wrong when it demands something the
architecture notes do not promise. The fix comes with an ordinary test in the crate it
belongs to; an input here keeps its meaning only as long as its generator reads the bytes in
the same order. Rules of the gate that the checks know to be missing are listed in
`checks/gate.rs` (`reported`) and at the calls in `checks/phone.rs`.

`soak` also runs a check on random bytes (`soak session 60`), prints how often the
interesting cases came up, and needs no nightly toolchain.

## Growth

An app or a page chooses the screen, so work that grows faster than its input freezes the
phone. `growth` times every operation on inputs of two sizes, from random recipes and from
shapes built by hand:

```
cargo build --profile timing --no-default-features --features tools --bin growth
target/timing/growth shapes          every shape at 2,000, 8,000 and 32,000 nodes
target/timing/growth screens 60      random screens for a minute
target/timing/growth texts 60        random texts for a minute
```

## Seeds

`seeds` writes the repository's captured trees, the replies of the simulator's tasks and the
messages the core itself writes into `corpus/` (`run.sh` calls it). What a run finds
interesting stays there too; the directory is not in git, the workflow keeps it between runs.
`seeds/<target>/` is for inputs worth keeping by hand.
