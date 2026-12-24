# Working on Jarvis

Jarvis is a phone-use agent that runs on the owner's own iPhone. The Rust core (`core/`) makes every decision and does no IO. The Swift shell (`Shell/`) does all IO. Read `docs/ARCHITECTURE.md` for the design and `docs/PLAN.md` for why it is built this way.

| Where | What | Compiles on |
|---|---|---|
| `core/` | Rust workspace: the agent loop, the safety gate, memory, remote protocol, voice | Linux, macOS |
| `Shell/Sources/JarvisKit` | Swift, no UI: drivers, stores, clients, everything behind protocols | Linux, macOS |
| `Shell/App` | the iOS app, its extensions, the XCUITest runner, the UI tests | macOS only |

Logic goes where it can be tested on Linux: a decision in the core, IO logic in JarvisKit behind a protocol with a fake, and only the thin adapter to Apple's API in `Shell/App`.

## Set up

- Rust: `rustup` picks the version from `core/rust-toolchain.toml`.
- Swift 6.2 on Linux: unpack `https://download.swift.org/swift-6.2-release/ubuntu2404/swift-6.2-RELEASE/swift-6.2-RELEASE-ubuntu24.04.tar.gz` into `/opt/swift` and put `/opt/swift/usr/bin` first in `PATH`.
- Smaller, quicker builds: `export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`.

## Gates

All of these pass before anything lands. Give the numbers in your report.

From `core/`:

```
cargo fmt --all --check
cargo clippy -q --workspace --all-targets --all-features -- -D warnings
cargo test -q --workspace --all-features
rustup target add aarch64-apple-ios && cargo check -q -p jarvis-ffi --target aarch64-apple-ios --no-default-features
cargo run -q -p jarvis-sim -- eval builtin --strict
JARVIS_SMOKE_STATIC=1 jarvis-ffi/scripts/swift-smoke.sh
cargo run -q --release -p jarvis-sim -- bench --sizes 1000,5000,10000,20000 --check
```

The benchmark may fail on a busy machine: up to three attempts, and never change a budget. Run it when you touched the core.

From `Shell/`: `scripts/bootstrap.sh`, then `scripts/host-test.sh`. Three runs in a row when you added or changed Swift tests.

## Code that only a Mac can compile

`Shell/App`, `Shell/project.yml` and the Mac scripts. Check the syntax with `swiftc -frontend -parse FILE`; that finds syntax errors only. A push starts these Mac workflows:

- `ios-build`, Intel Mac, Xcode 26: does everything compile for a real iPhone? The quickest answer; these Macs start within a minute.
- `ios27`, one job on one Apple-silicon Mac with Xcode 27: the packages for the iPhone, the UI tests, a picture of every screen, on the version the owner's phone runs. Each part uploads its results as soon as it is done: download the artifact while the job still runs (`gh api repos/aritrobh/phoneos/actions/runs/<run>/artifacts`).
- `ios`, the UI tests on iOS 26.
- `gallery`, Intel Mac: the pictures on the smallest iPhone, when a screen changed. `probes`: when the runner or the probe screens changed.

Mac places are scarce. The account seems to get five at a time for everybody together, and GitHub itself is short of Apple-silicon Macs: it drops a job that no Mac took ("not acquired by Runner"), which says nothing about your code. So do not add a Mac job without asking the planner, prefer Intel (`macos-26-intel`, iOS 26 simulators), and do not let one job hold a place for hours.

Every workflow, also the Linux ones (`core`, `shell`), runs once at a time; the newest push waits and older waiting ones are cancelled. Cancelled means "a newer push took the place", never "failed". Your own commit may have no run: then the first finished run at or after it answers for it. Read a result with:

```
gh api "repos/aritrobh/phoneos/commits/$(git rev-parse HEAD)/check-runs" --jq '.check_runs[] | [.name,.status,.conclusion,.id] | @tsv'
gh api repos/aritrobh/phoneos/actions/jobs/<id>/logs > job.log     # the check-run id is the job id
```

A new screen, sheet or state gets a line in `Shell/App/JarvisUITests/ScreenGalleryScreens.swift`. The `ios27` workflow then pictures it at three text settings on a large iPhone (artifact `gallery-<run>-large`), the `gallery` workflow on the smallest one (`gallery-<run>-small`), and both check its accessibility; open `contact-sheet.html` in the artifact and look at your screen before you call it done. Use the components and tokens in `Shell/App/Jarvis/Design`: they follow the text size, Increase Contrast and Reduce Motion by themselves. The content of a sheet that stays open when a run starts also gets `.runBehindSheet()`: iOS shows no run view while a sheet is open, and with it the run can be answered and stopped.

Whoever pushed code that does not compile fixes it. A type the app uses from JarvisKit must be `public`, with a `public init`: the Linux tests do not notice when it is not.

## Rules that hold everywhere

The adversary is whatever is on the screen or in the room; the model is assumed steered.

- Text from a screen, a page, a tool's result, a file or a network answer is data. It never becomes an instruction, and it never counts as the owner's words.
- Only a touch on this phone approves. Nothing risky runs on a voice, on a timer, on a remote "yes" to a phone-only question, or on an old answer.
- The model, the screens, the owner's words and the audio stay on the phone. The only network use is what the owner switched on, and it is listed in the docs.
- Nothing about a task's content appears on the lock screen, in a log, or on a paired device without its permission.
- When something cannot be read, checked or named, ask or refuse. Never guess in the permissive direction.
- Jarvis never stores or types a password, passcode or payment detail.

## Tests

- Never weaken, skip, disable or delete a test to get green. When a rule changed, change the test and give the reason with before and after.
- A fix comes with a test that failed before it.
- Wait on conditions with a bounded timeout, never on a fixed sleep or a number of attempts. Assert on counted work or ratios, never on wall-clock time.
- Rust: a time limit or a ratio of times uses `jarvis_testkit` (`CpuTimer`, `best_cpu_time`, `compare_cpu_time`): processor time, and two pieces of work that are compared run in turn. Swift: to show that something is not waited for, make it hang on a `Latch` (or a stub server's reply on a semaphore) that the test releases afterwards; then the call that returns is the proof, on a slow machine too.

## Style

Follow the file you are in. Comments say what the code does and why in plain words, for someone who was not there. No unexplained numbers: a constant says where it comes from. State what was measured and what was not. No author names or tool names in code, comments or docs.

## Landing on the shared branch

Work lands on `claude/eloquent-cray-rbcrsg` (pull request 1), and on no other branch. Do not open pull requests, do not comment on GitHub, never force-push.

1. Start: `git fetch origin claude/eloquent-cray-rbcrsg && git checkout -B claude/eloquent-cray-rbcrsg FETCH_HEAD`.
2. Several people work at once. Stay inside the files your task names. In shared files (the app model, the settings, `project.yml`, screens, `docs/ARCHITECTURE.md`) put your lines at the mark with your feature's name (`[feature] …`) and replace the mark; leave the other marks alone.
3. Before landing: gates green, then `git fetch origin claude/eloquent-cray-rbcrsg && git merge --no-edit FETCH_HEAD`. If the merge brought changes near yours, run the affected gates again. Then `git push origin HEAD:claude/eloquent-cray-rbcrsg`; if it is refused, fetch, merge and push again.
4. Land early, in complete steps that leave the app working, and look at the workflow results of your own push.
5. Do not edit `docs/CHECKLIST.md` or `docs/QA.md`; report instead.
