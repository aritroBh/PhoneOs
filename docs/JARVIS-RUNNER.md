# Jarvis's own runner

Date: 2026-11-24, last changed 2026-12-24 (a runner that starts by itself, section 4b). Status: the protocol, both ends and the runner's life cycle are built and tested on Linux. The simulator tests run both ends over real sockets, in one process and in two. **Nothing here has run on a phone.** Section 5 says what is unproven and which device spike settles each point.

## 1. Why

The core trusts a typed UI tree: roles, frames and flags. The safety gate decides on it. Today a phone has only the third-party runner's text format, which on-screen text can forge (docs/RUNNER.md 2.1), so every state-changing action on such a screen asks first. The simulator tests already use a typed runner (`XCUITestPhoneRunner`), in process. This feature gives the phone the same typed path:

- a Jarvis-owned XCUITest runner process (`JarvisRunner`) serves `XCUITestPhoneRunner`;
- the Jarvis app talks to it over loopback TCP;
- every byte is authenticated.

## 2. Parts

| Part | Where | Tested on |
|---|---|---|
| Protocol: handshake, frames, AEAD, message codec, two sans-IO state machines | `core/jarvis-runner` | Linux (Rust) |
| FFI: `JarvisRunnerClientChannel`, `JarvisRunnerServerChannel`, wire records | `core/jarvis-ffi/src/runner_channel.rs` | Linux (Rust, Swift smoke) |
| Byte-stream abstraction, in-memory pipe | `Shell/Sources/JarvisKit/Runner/JarvisRunner/RunnerByteStream.swift` | Linux |
| `RunnerServer`: any `PhoneRunner` on any stream | `.../RunnerServer.swift` | Linux |
| `JarvisRunnerClient`: a `PhoneRunner` | `.../JarvisRunnerClient.swift` | Linux |
| `RunnerKeySource`, `ProvisionedRunnerKeySource`, `LaunchKey` | `.../RunnerKeySource.swift` | Linux |
| `RunnerHost`: the runner from the start of its test on (key, port, opening Jarvis, what its screen says) | `.../RunnerHost.swift` | Linux |
| `RunnerFacts`: what the runner says about itself in a note of every snapshot (started, test began, opened Jarvis, processor time) | `.../RunnerFacts.swift` | Linux |
| `RunnerBackgrounding`: the runner leaves the front while XCTest starts | `.../RunnerBackgrounding.swift` | Linux |
| `AutomationPermission`: whether iOS still lets the runner see and tap | `.../AutomationPermission.swift` | Linux |
| `RunnerReadiness`, `RunnerWatch`: where the runner stands, for the owner; the app finds it by itself | `.../RunnerReadiness.swift` | Linux |
| `JarvisBundleIds`: which app is Jarvis, which is its runner, from facts of the running package | `Shell/Sources/JarvisKit/Support/JarvisBundleIds.swift` | Linux |
| Setting `runner_kind` (`jarvis` default, `text_runner`), coordinator choice | `JarvisSettings`, `JarvisCoordinator` | Linux |
| NWListener / NWConnection streams, the Keychain | `Shell/App/RunnerNetwork/` | simulator QA |
| The runner's first code and the serving UI test | `Shell/App/JarvisRunner/`, target and scheme `JarvisRunner` | `Shell/scripts/runner-alone-sim.sh` (simulator) |
| XCUITest runner, the runner's screen, opening Jarvis (shared by both test bundles) | `Shell/App/RunnerXCUITest/` | simulator QA |
| Simulator proofs: both ends in one process; the hand-over between two | `Shell/App/JarvisUITests/JarvisRunnerLoopbackTests.swift`, `RunnerHandoverTests.swift` | simulator QA |
| App wiring (key adoption, client, watch, Apps screen) | `AppModel.swift`, `AppsView.swift` | simulator QA |

## 3. Protocol (version 5)

```text
frame        = length (u32 BE, of body) || body           1 <= length <= limit
ClientHello  = 0x01 || "JRUN" || version || Nc (32) || name of the lasting key (16) || name of the launch key (16)
ServerHello  = 0x02 || "JRUN" || version || Ns (32) || mac_s (32)
ClientFinish = 0x03 || mac_c (32)
Data         = 0x10 || counter (u64 BE) || ChaCha20-Poly1305 ciphertext || tag (16)

name  = HKDF-SHA256(salt = "jarvis-runner v1 name" || Nc, ikm = key, info = "lasting" / "launch")
th    = "JRUN" || version || Nc || both names || Ns
prk   = HKDF-SHA256-Extract(salt = "jarvis-runner v1" || Nc || Ns, ikm = lasting key)
     or HKDF-SHA256-Extract(salt = "jarvis-runner v1 launch" || Nc || Ns, ikm = launch key)
k_mac, k_c2s, k_s2c = Expand(prk, "mac" / "client-to-server" / "server-to-client")
next  = Expand(prk, "lasting-key")                        from a launch key only
mac_s = HMAC-SHA256(k_mac, "server-finished" || th)    mac_c = HMAC-SHA256(k_mac, "client-finished" || th)
nonce = direction (0x43 c→s, 0x53 s→c) || 0 0 0 || counter     aad = "JRUN" || version || 0x10 || counter
```

- **Order.** The client sends its hello. The server answers with its nonce and its proof. The client checks that proof before it sends anything else, so a server without the key never sees a request. The client then sends its proof. The server accepts no request before checking it.
- **Two keys (version 4).** Both apps keep one lasting key. They come to it through a launch key: the runner makes it for one start of Jarvis and hands it over in the environment of that start (section 4b), where others may read it later. So a launch key is good for one handshake, and `next` from that handshake is the lasting key of both from then on; the launch key alone does not give it. Each side may hold one key of each kind. The client names its keys in its hello, so the server knows which one to prove (the lasting one where both fit); a name is new in every hello, says nothing to anyone without the key, and is random for a key the client does not have. A key never counts as the other kind, and a changed name breaks both proofs. The order makes it safe to stop either app at any moment: the client stores `next` before its proof leaves, the server when it has that proof and before it answers anything.
- **Fresh keys per connection.** The nonces are derived by HKDF from 32 or more bytes of shell entropy per connection, so every connection gets fresh keys.
- **Strict counters.** Each direction keeps its own counter, starting at 0. A frame must carry exactly the next value. Replay, reordering, a dropped frame and a frame played back in the other direction all fail authentication, and a failure closes the channel.
- **Limits.** Limits are checked as soon as the 4 length bytes arrive, before anything is buffered:
  - before authentication: the exact handshake sizes (70 bytes to the server, 70 to the client);
  - after authentication: 256 KiB client→server and 16 MiB server→client.
  
  The body buffer grows only with bytes that actually arrive.
- **Messages.** The plaintext of a data frame is `kind || request id (u64) || not_after_ms (u64, requests only) || body`. A compact binary codec covers exactly the `PhoneRunner` surface over the `jarvis-proto` types:
  - requests: `hello(version)`, `snapshot(include_screenshot)`, `perform(RunnerCommand incl. expect; `touch_key` since version 5: the runner touches a key of the keyboard only while it lies there)`, `lock_state`, `stay_awake` (version 4; the lock state too, below), `viewer_screenshot`, `front_bundle_id`;
  - replies: `hello(version, runner)`, `snapshot(typed tree (each node with its `filled` mark, version 4: a secure field holds something, never what), app, size, keyboard, orientation, locked, lock state, tree cut (version 3), notes, screenshot bytes)`, `performed(RunnerResult)` (keeps `failure`: locked, stale, unanswered, a banner that stays, other; a Jarvis that does not know the kind takes the reply for no answer), `lock_state`, `viewer_screenshot`, `front_bundle_id`, `error(message)`, `busy(operation, app, for_ms)` (version 4; answers any request).
- **Trees.** Trees are written and read iteratively in pre-order: each node, then its child count. No input can exhaust a stack. Limits: 100,000 nodes, depth 160 (`jarvis_proto::MAX_TREE_DEPTH`, the root is level 1), 256 notes, 15 MiB screenshot. Numbers must be finite, strings must be UTF-8, and no bytes may follow a message.
- **Oversize screenshots (review pass 33).** A snapshot's screenshot larger than 15 MiB (`MAX_SCREENSHOT_BYTES`; a noise page on a 1320 x 2868 screen can encode a PNG that large) is left out by the encoder, not refused: the snapshot goes out with its whole tree and no screenshot, and its notes end with "the screenshot was too large to send; this observation has no screenshot" (`SCREENSHOT_TOO_LARGE_NOTE`; it takes the last note's place when 256 are already there). The client hands the notes on as for any observation (the driver shows them in the run's notes); the core gets no screenshot, as when none was taken, decides on the element list (a text request, no image) and tells the model no picture came (`NO_SCREENSHOT_NOTE`). Before, the encoder refused the snapshot, the server answered an error reply, and every look with a screenshot failed until the task ended "Could not read the screen". The shell builds the screenshot's bytes before the FFI call and sends them unchanged (nothing changed there); a viewer screenshot that large is still answered with an error (the Live view shows no frame). The wire format is unchanged.
- **Cut trees (version 3, review pass 31).** The encoder never refuses a tree for its depth or its node count: it writes no node deeper than 160 levels (the children of a node at the bound are left out) and the first 100,000 nodes in pre-order, and sets the snapshot's `tree_cut` byte (after the lock state) — as it does when the runner's own copy already cut the tree (`RunnerWireSnapshot.treeCut`, from `UiTreeBuilder`'s `treeCut`). The client hands the flag on (`RunnerObservation.treeCut` → `Screen.treeCut`), and the core reads the screen as incomplete: every action that touches it asks, Home leaves it. Before, a deeper tree was "the reply could not be encoded: tree depth": the screen could not be read at all and the task failed after four looks. The decoder still refuses a tree past either bound (no encoder sends one). **Byte budget (review pass 32):** the encoder also stops the pre-order prefix before the first node that would not fit the server frame (16 MiB less the seal, 4 KiB of headroom, the snapshot's other fields, its notes and its screenshot) and flags the cut, so a snapshot always fits the frame; each of a node's texts (label, value, identifier, placeholder, `Other` role name) is at most 64 KiB (`MAX_NODE_STRING_BYTES`), cut at a character boundary, and a cut text flags the tree too, because the safety rules read label text. Before, 20,000 text nodes with 1,000-byte labels encoded to about 21 MB, the server answered "the reply is too large", every look failed and the task ended "Could not read the screen". The wire format is unchanged. Version 2 peers are refused in the hello, as version 1 peers were; the frame and message limits are unchanged; a snapshot grows by one byte.
- **Expiry (version 2).** Every request carries `not_after_ms`, under the AEAD: the last instant at which the runner may act on it, set by the client from its own deadline for that call (connecting included). The server channel is given `now_ms` with every `receive` and refuses a request received later (`RunnerError::Expired`, problem `expired`; the channel closes and nothing is surfaced). The boundary is inclusive (`now == not_after` is accepted). The server keeps the latest `now_ms` it was given, so a clock reading that goes backwards cannot make an expired request current again. The check is made on receipt, and once more by the runner directly before every event (`GesturePermit`, below). Version 1 peers are refused in the hello (no negotiation); a request grows by 8 bytes, every limit is unchanged.
- **The clock.** Both processes run on one phone and read the same counter: `RunnerUptimeClock.nowMs()` = `clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) / 1e6` on Apple platforms, i.e. `mach_continuous_time`, one kernel-wide count since boot that never goes backwards and keeps counting in sleep (Linux tests: `clock_gettime(CLOCK_BOOTTIME)`). Rust reads no clock; the shell passes the values in, as it does for `jarvis-remote`'s hub.
- **One call at a time, and what became of it** (`RunnerCalls`). XCTest does its work on one thread, and a call into it cannot be ended from outside: an app that hangs can hold a look or a tap for minutes, and everything behind it (`docs/research/iphone/xcuitest-speed.md`). So the runner is never asked a second thing while the first has not come back.
  - Another request waits for the call that is open, as long as that one had time itself; then the answer is `busy`: with what, on which app, for how long. A look waits longer, until its own time is over, because after a call that was not answered Jarvis looks first.
  - A look that took too long is not made again: the next request for the same look gets the answer of the first when it comes. Nothing was done on the phone in between, so it is as good as that of any slow look.
  - Directly before every event, in the same step on the main thread, the runner takes the command's `GesturePermit`. The server gives the permit up when the command's time is over or its client is gone. Whoever comes first decides, so there is no moment in between: a command without an event is reported as not carried out and never is, and one that had begun as `unanswered`: it may have happened, and Jarvis looks before anything else.
  - The server reads the connection while it carries a request out, so it learns at once when the client is gone (Stop, Jarvis closed), and gives up what that one asked for.
- **How a screen is read** (`BoundedReader`; `DirectTree` asks XCTest). `XCUIElement.snapshot()` asks for the whole tree at once. It knows no time limit, and it fails on a page nested deeper than about 56 to 64 levels (`docs/research/iphone/what-it-means.md`, 1.3 and 1.7). So the runner asks XCTest's accessibility client itself, by a private method, for eight facts about each element.
  - One request goes 56 levels deep, brings at most 50 children of an element, and ends after 5 s (20 s for the first tree after a start). An app that refuses so many levels is asked for 40, 24 and 12; what worked is remembered.
  - The 5 s are set in the two places where XCTest keeps them: on iOS's side, and on the runner's own for the length of a tree (`RequestLimit`). When one of them does not take them, a look says so once, and the request is used all the same.
  - XCTest does not say where it cut. So an element on the last level is asked again, and so is one that has as many children as were asked for: first with 200; then a list for its cells on the screen, anything else with 2000. What is on the screen comes first. Further requests end after 5 s or 100 of them.
  - What was not read in the end is marked, and the core treats the screen as incomplete.
  - The names in the request are Apple's and can change. The first answer is compared with `snapshot()`, on SpringBoard. When a kind of fact is missing, or the method is, the runner reads with `snapshot()` as before, and the notes of the look say so.
- **An app that hangs** (`HungApp`). Its tree does not come within the 5 s. The runner is free after that, and SpringBoard can be read while the app hangs.
  - Jarvis hears which app does not answer and since when, and looks again. After 20 s the runner goes to the Home Screen, within the same look: the core ends a task after four looks in a row that failed. When that brings no tree either, it opens Settings past XCTest (`WayOut`). Then only the owner can help.
  - An app that is just starting is asked again every 250 ms for 5 s.
  - A call that hangs in XCTest itself for 25 s (Jarvis has given up on it 9 s before) gets the same help from another thread (`RunnerCalls`, `PhoneRunner.leaveHungApp`). *Device check: whether iOS lets the runner open an app that way, and whether the call then comes back.*
- **How it touches** (`Touching`, `PointOwner`, `FreshApp`).
  - A tap stays down for 0.2 s: XCTest's own stays for 0.067 s, which some switches miss. Sideways a drag leaves the screen while it moves, or a page would not turn.
  - A drag up or down slows down until the finger stands, and stays for 0.1 s: the page stops where the finger does (`Touching.pull`). A rest alone does not do it: a list throws its page with the speed it heard of last, and hears nothing while a finger only rests; after XCTest's own drag with a rest of 0.2 s it ran on by 147 of 300 points (iOS 26.5, run 51719784390). XCTest can send such a finger and has no public name for it (`JarvisMoveFinger`); without it its own drag is taken, and a look says so once.
  - The place is counted from SpringBoard, not from the app in front: XCTest asks the owner of a place for its frame before every touch, and an app that hangs does not answer. (An app that lies on its side is asked itself.)
  - Directly before a touch the runner asks iOS whose element lies at that point, about 25 ms on an iPhone. The Home Screen or another app there: the touch is refused as stale, whatever state iOS gives the app that was planned on. The same question, at up to three points, tells whether the app launched last is really in front. XCTest's own method for it raises with Xcode 26.6; then the runner asks iOS's test service itself, for 0.3 s at most (`JarvisElementAtPoint`). Without an answer the state is believed.
  - The first touch in an app that was closed waits until 2.8 s after it opened.
  - XCTest returns from a failed event as from any other and only records an issue. An issue during an event now makes its result `unanswered`, and Jarvis looks.
  - After Home the app must be gone within 2 s. If it is not, the runner swipes up from the lower edge, once.
- **The phone stays awake while the model computes** (`KeepAwake`). iOS counts touches and keys as use, and reading the screen is neither: set to 30 s, an iPhone locks itself while the model thinks. While the model or a tool works, the driver asks `stay_awake` in place of `lock_state` every 3 s, and the runner presses Shift, with no other key, when the phone was not used for 10 s. The key hides a keyboard on the screen for about 1.2 s, so with one up it comes after 20 s and then every 25 s, and the next look or command waits until the keyboard is back. While Jarvis waits for the owner the phone may lock.
- **Pictures** are taken only when somebody asks for one, as JPEG, and upright. The app in front is read again after a picture; when it is another one, the look is made again, so a picture never shows an app the look does not name.
- **Processor time** (`RunnerPace`). iOS ends an app in the background that computes for 48 s within 60. The runner keeps to 30: above that it rests before the next look or command, 5 s at most each time.
- **Deadlines** (`JarvisRunnerTiming`, derived from `DriverConfiguration()`; a test asserts the order): server 16 s < client 18 s < driver 20 s, for reads and for commands (a `wait` adds its own duration on both runner layers). The driver's deadlines are unchanged. Connecting takes at most 5 s, inside the client's deadline; when it took long, the server answers earlier than its 16 s, so that its answer still comes before the client gives up.
- **Who is served.** One client: the connection that proved the key last. Only Jarvis has the key and it has one client, so a second connection with the key is Jarvis started anew, or Jarvis after it gave the first one up; the first one is closed. Connections without the key wait beside the client, 8 at most (`RunnerServer.maxUnproven`) and each for 5 s at most; one more closes the oldest. So a program that only connects keeps nobody out. (Until 2026-12-24 whoever connected first had the one place, and Jarvis was turned away.) A connection that already knows its peer closed it (`isKnownClosed`) does not count. Each connection has a number, so a serving task that ends late never closes or reports a newer one.
- **Idle connections.** The server closes an authenticated connection with no request for 120 s (`serverIdle`). An active run talks to the runner every few seconds (lock watch every 3 s, unlock polls every 2 s), and the client replaces a connection it has not used for 100 s before using it, so the server's cut never meets a request in normal use; an idle or paused app simply connects again. The idle check runs on the server's injected clock (`checkIdle()`), so tests move a clock instead of waiting. A connect that completes after the client gave up closes its own stream at once.
- **Connecting again.** A connection that ends before the hello was answered has carried nothing of a request. The client makes it again every 200 ms, for any request, for as long as connecting may take (5 s, inside the call's deadline); then the call fails as `turnedAway`. If a later connection was closed by the runner (its idle cut, a restart), the client retries once on a fresh connection (new channel, new entropy), within the same deadline and `not_after_ms`: any request when none of its bytes was sent (the stream already knew it was closed, or refused the write with `RunnerStreamClosed`, which promises nothing left); a read (snapshot, lock state, screenshot, front app) also after it was written, since reads have no effect. A `perform` any byte of which may have left is never sent again; its failure is reported. On the phone `NWRunnerStream` does not know a peer's close before writing (TCP accepts the write), so there an idle-cut `perform` fails once and is reported; the client's own 100 s retirement makes that rare. `NWRunnerStream.isKnownClosed` is true once the stream knows its connection is over: its own `close()` was called, a receive saw the peer's end or an error, a send failed, or the `NWConnection` is `.cancelled` or `.failed`.
- **The stale-screen check at the runner.** `perform` carries the command's `expect`. The runner compares it with the app in front in the same step as the gesture (`XCUITestPhoneRunner`: the same main-actor hop) and answers `stale` (nothing done) when another app is in front or none can be read. A served runner that cannot check (`verifiesFrontApp` false) gets no command carrying an `expect`: `RunnerServer` answers `stale`. The driver's `FrontAppGuard` still reads the front app first; for a runner that `verifiesFrontApp` (Jarvis's client, the in-process XCUITest runner) a read that throws refuses the command instead of sending it unchecked. **No event while a notification banner is up** (Mac run 138): XCUITest holds every event it synthesizes while a banner is up (its interruption handling waits up to 15 s for the banner to go, then sends the event onto whatever is on the screen by then: a tap sent at 47.32 s was synthesized at 52.96 s, seconds after the runner's check). So the runner sends no tap, long press, swipe, typing or typed key while SpringBoard shows a banner (`BannerGate`, JarvisKit): it waits for the banner to go, at most 10 s (inside the 16 s server command deadline), and answers `stale` either way ("a notification banner was up; the gesture was not carried out"); the caller looks again. Home (a device button), launching, opening a URL and waits send no element event and are not held back. **System surfaces** (Mac run 139): Control Centre, Notification Centre and the App Switcher pulled over an app leave the app in the foreground; the runner reads them from SpringBoard's tree (`cc-root-folder-view`, `SBCoverSheetWindow` without the lock screen's signature, `handoff-banner`; `SystemSurface`, JarvisKit; run 146: likewise SpringBoard's own edit mode `DeleteButton`, App Library `dewey-pod-view` and open folder `…, Folder name`, which keep the Home Screen's icon container) and reports the top layer as `unknown.front.app` with a note naming the surface, nothing of it read; a command planned on the app is `stale` while one is up, one planned on a surface is `stale` once it has gone or another is up; the banner gate does not wait under a surface (Notification Centre's rows carry the banner's identifier); Home dismisses all three. One existence query on SpringBoard covers an alert, a banner and the surfaces (SpringBoard's tree only when it says yes): per look 2 → 1 queries, per gesture 3 → 2. **Open window:** a banner or a system alert that comes up between the runner's last check and XCUITest's own event cannot be kept out from XCUITest; a call that took longer than a held event explains (4 s plus the command's own duration) is said in the next observation's notes ("the gesture was held N s by the system; the screen may have changed before it landed"); the result itself stays as XCUITest gave it.
- **Typed only.** This protocol has no text-tree form.
- **One request at a time.** A reply must carry the outstanding request's id and answer its kind, or be an error.
- **Replies that cannot be sent.** A reply the server cannot encode, or one that is too large, is replaced by an `error` reply, so the client never waits for nothing.
- **Primitives.** HKDF-SHA256, HMAC-SHA256 (constant-time verify) and ChaCha20-Poly1305 from the RustCrypto crates `jarvis-remote` already uses, at the same versions. No new dependency. Keys are zeroized on drop. Rust has no randomness of its own; the shell passes entropy, as it does for remote control.

## 4. Threat model of the loopback channel

- **Assets.** The typed tree the safety gate trusts, and the commands that act on the phone. Commands include typed text, which may hold profile values.
- **Attacker.** Any app installed on the phone. It can connect to 127.0.0.1 ports and bind a free port first, and it can read nothing of either process.
- **(a) A stranger sends commands to the runner.** It cannot produce `mac_c`, so the server never delivers a request. It also cannot replay a recorded session: the server's fresh `Ns` changes every key.
  - Tests: `a_client_with_the_wrong_key_gets_nothing`, `a_recorded_session_replayed_into_a_new_connection_fails` (Rust); `wrongKeyClient`, `wholeSessionReplay` (Swift).
- **(b) A stranger squats the port and serves forged "typed" trees.** It cannot produce `mac_s` over the client's fresh `Nc`, and it cannot replay an old server hello. The client sends no request, accepts no reply and reports `JarvisRunnerError.unauthenticated`. The driver treats that like an unreadable screen; it never becomes an observation, and the app never falls back to the text runner.
  - Tests: `a_squatting_server_is_never_trusted` (Rust); `squatter` (Swift); step 4 of the simulator test.
- **Tampering.** Changing any byte of the handshake or of a frame is detected.
  - Tests: `handshake_tampering_is_detected`, `bit_flips_in_a_real_session_are_caught`.
- **Garbage.** Random bytes in random splits never panic, take bounded time and never yield a message.
  - Tests: `random_bytes_never_panic_and_never_yield_a_message` (Rust); `randomBytes` (Swift).
- **Not defended.**
  - **Denial of service.** A stranger can squat the port, or open connections so fast that Jarvis's own is among those that have to make room (more than 8 in the milliseconds Jarvis needs to prove the key). Jarvis then has no runner and says so ("Not recognised", "Kept busy"). Even a stranger that does this between Jarvis's front-app read and its command cannot make an unchecked command: the read failing refuses the command, and the runner checks `expect` next to the gesture.
  - **The fixed port reveals that a runner is present** (accepted, twenty-first review LOW-4): any app can see that something listens on 127.0.0.1:47831. It learns nothing more: it cannot complete the handshake.
  - **A stolen key.** Anyone who reads the key (a jailbroken phone, a debugger) can do what the app can.
  - **A compromised phone.**
  - **Traffic analysis.** Frame sizes are visible to nothing on loopback but the two processes and the kernel.
- **Accepted design limits.**
  - There is no forward secrecy beyond the per-connection keys (no DH): a leaked key decrypts recorded loopback traffic. Recording loopback traffic needs privileges another app does not have.
  - The same for a launch key: whoever has it and recorded the loopback traffic of its one handshake could work out the lasting key.
  - The lasting key lives in the Keychain of both apps (this device only, after first unlock) and stays until one side loses it. It leaves neither app. No key is ever logged or put in a URL, a file, an error or `Debug` output.

## 4a. Twenty-first review (adversarial, 2026-11-24)

Result: no HIGH, one MED, four LOW; all fixed or accepted here, the reviewer's 19 probes kept as regression tests (`core/jarvis-runner/tests/review.rs`, `core/jarvis-ffi/tests/runner_review.rs`; the version probe now also refuses version 1).

- **MED-1, the stale-screen check failed open over this runner.** A failed front-app read counted as "cannot tell" and the command went out unchecked, and the client sent no `expect`. Fixed: `expect` travels with the command and the runner checks it next to the gesture; for a runner that `verifiesFrontApp` a failed read refuses the command.
- **LOW-1, a leaked authenticated connection.** A connect completing after the client's deadline was never closed and held the only slot. Fixed: it closes itself; the server also closes idle authenticated connections (120 s).
- **LOW-2, inverted timeout layering** (driver 20 s inside client 35/50 s inside server 30/45 s). Fixed: server 16 s < client 18 s < driver 20 s, from one place.
- **LOW-3, requests had no expiry.** Fixed: `not_after_ms` (protocol version 2).
- **LOW-4, the fixed port reveals a runner.** Accepted (section 4).

## 4b. A runner that starts by itself

Until 2026-12-24 the runner served only when Xcode's scheme told it to. On an iPhone it now serves whenever its process runs: started by its icon, by `devicectl` or by Xcode. (In the simulator it still needs `JARVIS_RUNNER_SERVE=1`.) Does that open a new hole?

**The order.**

1. XCTest loads the runner's code and makes a `JarvisRunnerStart`. It turns off XCTest's recordings, shows the runner's screen, and gets the app out of the front (`RunnerBackgrounding`): after 2 s in front with nothing over it, as if the owner had swiped up, for as long as XCTest starts (at most 90 s). XCTest runs UI tests from the background only and ends a runner that is still in front after 30 s; on iOS 27 its own way out often does nothing. While something covers the app, the runner stays: that is iOS asking for the passcode, and leaving would cancel the question.
2. The test begins (`RunnerHost`): the runner takes the lasting key from its own Keychain, if there is one yet.
3. Then the port. From its first moment it answers only to a client that proves a key. There is no time in which the runner serves without one.
4. Then Jarvis. With a lasting key, the runner brings Jarvis to the front as it is. Only when Jarvis does not use the runner within 8 s, or when there is no lasting key yet, it makes a launch key (32 bytes from the system's random source) and starts Jarvis with it in the launch environment. The difference matters: an app can only be given an environment when it is started, so a running Jarvis is ended for it, with its loaded model and whatever it was doing.
5. Jarvis takes the launch key out of its environment into memory, looks for its runner, and both store the lasting key that comes out of this first handshake.

**A launch key may be read by others, so it must be worth nothing by then.** XCTest writes every launch down with its environment (seen in a result bundle of this project's own UI tests). After a run by Xcode that record is on the Mac; whether a runner on its own writes it into the iPhone's log is not known. What bounds it: the first client that proves any key uses the launch key up; a new start of Jarvis replaces it; and when nobody comes, it is good for ten minutes (`LaunchKey`). Jarvis for its part forgets it with the runner's first answer. Neither app ever stores it. Tested, with the real protocol on both sides:

| What happens | Then |
|---|---|
| Jarvis is ended after it stored the lasting key and before the runner heard of it | The runner still waits for the launch key. Opened by its icon, Jarvis says "Not recognised"; Open Jarvis on the runner's screen starts it with a new launch key. |
| Jarvis is ended after the runner heard of it and before the first answer | Both have the lasting key. |
| The runner is ended before Jarvis looked | The next runner does not know that launch key. Jarvis goes on with the lasting key if there was one, else it is started again. |
| The runner is opened by its icon, or by Xcode | It has the lasting key, and Jarvis stays as it is. |
| Two starts of Jarvis in quick succession | Only the second launch key counts, also when the first is proved at that very moment. |
| Jarvis is started with an environment of an earlier start | It goes on with the lasting key and forgets the old one. |
| A Jarvis that has the lasting key is started again all the same | It keeps that key; the launch key is used up. |

**What is left.** Somebody who reads the launch key in the second between the start of Jarvis and its first look, and has a program on this iPhone, can be faster than Jarvis. That takes the Mac the runner was started from, or one this iPhone trusts. The runner then serves that program and Jarvis says "Not recognised". Open Jarvis on the runner's screen makes a new key and the program's stops working, unless the program is using the runner at that moment.

**Who can give Jarvis a key?** Only a process that can set another app's launch environment. On an iPhone that is the test framework's system service, on behalf of a runner app whose UI automation the owner allowed with the passcode, or a Mac this iPhone trusts. An ordinary app can open another one through a URL; that carries no environment. Another UI-automation runner the owner installed (LoopCtrl, iCTRL) could do it: such an app already reads every screen and taps every button, so it gains nothing. *Device check: R2 (b).*

**Who can start the runner?** The owner; a trusted Mac; and perhaps another app: the runner declares no URL scheme, but SideStore gives every app it signs one of its own (`sidestore-<id>`). An app that uses it to start a runner that is not running makes Jarvis come to the front, no more. An app that uses it while the runner runs brings the runner's screen to the front: nothing starts over, and Jarvis is not touched. It gets no key and no answer either way. Accepted: a nuisance, no more than opening any app is.

**What can a third app do between the start and the hand-over?**

| It tries to | What happens |
|---|---|
| take the port first | The runner cannot listen, says so on its screen, does not open Jarvis, and tries again. Jarvis, looking for its runner, meets a program that cannot prove the key and sends it nothing (`wrongKey`). |
| take the port beside a running runner | Refused by the system: the runner does not share its port (`allowLocalEndpointReuse` is off, for this reason). |
| connect to the runner before Jarvis does | It has no key: closed at the first wrong proof, or after 5 s of silence. Jarvis is served beside it. |
| crowd the port, so that Jarvis cannot show that it has the key | Jarvis is left as it is, and the runner's screen says "The runner is kept busy". Starting Jarvis again, which ends what runs in it, then takes a touch by the owner. |
| be opened in Jarvis's place and receive the key | It would need exactly the bundle id the runner works out from its own signed package (`JarvisBundleIds`): the id it was built with, or that id with the signer's own team id added. The second kind belongs to the account that signed the runner, and so does an id of the owner's own, which `install-on-iphone.sh` makes. The id in the source (`dev.jarvis.app`) belongs to whoever registers it first, for a store app too; so a signed runner that runs under it, or under any other id, hands out no key and serves nothing ("This runner cannot find its Jarvis"). |
| read the key | Another app sees neither Jarvis's environment nor the Keychain of either app. The lasting key is in no log, file, URL or error; the launch key may be in XCTest's record (above), and Jarvis removes it from its environment once it has it. One exception, for everything Jarvis keeps in the Keychain: an app signed with the same Apple ID can ask for Jarvis's part of it, and sideloading tools grant what an app asks for. So sign nothing you do not trust with the Apple ID that signs Jarvis. |

**Later.** The lasting key stays the same until one side loses it. "Open Jarvis" on the runner's screen works as step 4 does with a key from before. Each time Jarvis comes to the front it looks for its runner until it has found it, also in the middle of a task, and for as long as the runner waits when its tasks use the other runner. So the runner does not take a model that thinks for half a minute, or one look that failed, for a Jarvis without a key.

**When iOS stops Jarvis in the middle of a task.** A call, an alarm or another app can take the sound that keeps Jarvis running, and iOS then suspends it; the runner goes on. So the runner looks every 2 s whether a Jarvis at work has gone silent (`RunnerHost.bringBackSuspendedJarvis`). At work means that its last question about the phone was `stay_awake`, which it asks every 3 s while the model or a tool works. `lock_state` is what it asks while it waits for the owner, and once at the end of a run: from then on silence means nothing. After 10 s without a word the runner opens Jarvis as it is, and the task goes on from a fresh look (`docs/ARCHITECTURE.md`, *Background running*).

- Once for each silence: an owner who goes on to another app is left alone.
- Never during a call (`CXCallObserver`: whether one goes on, nothing else), on a locked phone or over Jarvis itself. It is made up for once that is over.
- Not when the connection has ended. iOS keeps the connection of an app it suspends; an owner who closes Jarvis in the app switcher ends it.
- It touches nothing in between: the runner acts only on a request, and refuses one that comes too late (`not_after_ms`).
- A run whose model always answers within 3 s never asks `stay_awake`. When iOS stops that one, the owner has the notification.
- No phone has shown yet that iOS lets the runner open a suspended Jarvis after a call.

**When iOS takes the permission away.** Holding both volume buttons ends UI automation on the whole iPhone, whatever Jarvis or the runner do: that is the owner's stop. Other projects saw it end by itself too: after a lock, after an hour and a half without use, after a night. The runner's process then goes on, its port answers, and a tap returns as after any other tap although nothing was touched. XCTest says it ("Not authorized for performing UI testing actions", `XCTDaemonErrorDomain` code 41) only in the error of a failed snapshot and in the issues it records; the runner listens to both (`AutomationPermission`).

- During a task, a look or a command that meets it fails and says so, and the task ends.
- Outside a task nothing would notice. Jarvis asks its runner every 15 s which app is in front, and that is answered by queries, which find nothing instead of failing. So when nobody has used the runner for 10 s, it reads SpringBoard's tree first: that fails.
- Apps > Runner and model then says "Stopped by iOS" instead of "Connected", and the runner's own screen says what helps: close it, open it again. No other project got the permission back without a new start.

Nothing starts the runner again but the owner: neither app has code for it, and every start may ask for the passcode.

**What is on the screen is not kept.** XCTest films UI tests by default. The runner turns that off before the first test, and its own log holds kinds of events only.

**What XCTest does by itself.** Three things that Jarvis cannot use (`docs/research/iphone/what-it-means.md`, 1.4 and 1.5). The runner changes them for its own calls (`XCTestHabits`: private methods, each looked up by name and compared with the form it is written for; one that is missing changes nothing and is named in the notes of a look).

- It answers an alert that is in the way of a touch, with the alert's cancel or default button. An alert that came up between the runner's last check and the touch would be answered without the owner. Now it stays, and the next look finds it.
- It waits 30 s for the answer to a question about an element. For the runner's own questions 10 s.
- It waits for the app to be idle before and after every touch and before every question, up to a minute. A tap with the keyboard up took 26 s that way, and one that still waited there when Jarvis gave up landed later. The runner waits itself, before the look that follows a command (`StillScreen`): until pictures of the screen, taken every 150 ms and made as small as 32 × 64 fields of brightness, have shown no movement for 0.6 s, at most 2 s. They are compared and forgotten.

**Left as it is:** a third app can take the port, or crowd it. Then Jarvis has no runner and says so (section 4, denial of service).

The fixed port is also what keeps a relay out today: an app that bound the runner's port could only forward bytes it cannot read, and no other port carries Jarvis's traffic. A port chosen by the runner (and passed with the key) would let a stranger sit between the two processes and hold requests back; that must not land without the request expiry, which now exists.

Unverified items the review listed (added as spikes R6 and R7 below):

- whether `NWListener` with `requiredLocalEndpoint` = 127.0.0.1 binds loopback only on a device;
- whether XCTest records `launchEnvironment` in Mac-side logs or the result bundle: it does, so what travels there is good for one handshake (section 4b).

## 4c. Compared with the research of 2026-12-24

`docs/research/iphone/runner-alone.md` lists what Jarvis must do for a runner without a Mac. Built: its points 1, 2, 4, 6, 7 and 10, the first halves of 3 and 5, and of 9 what the two apps can tell apart ("Not running": the runner is closed; "Stopped by iOS": the passcode was not entered). Points 11 to 13 are in `docs/INSTALL.md`, 14 is corrected, and 22, 29 and 31 were so before. Points 23 and 25 to 27 belong to other parts of Jarvis. Not taken:

| Proposal | Why not |
|---|---|
| 3, second half: starting a hung runner again | Only the owner can open an app, and each start may ask for the passcode. Jarvis says that the runner does not answer. |
| 5, second half: remembering when the passcode was last entered, to warn before the next question | The question comes when the owner opens the runner: the same moment the warning would come. |
| 8: opening the runner by a URL while Jarvis is in front | Only SideStore gives the apps it signs a URL; Xcode and iloader do not, and the runner's app is made by Xcode. Worth an own scheme if S1 shows that the runner has to be opened often. |
| 8: starting the runner through the iPhone's developer services, in the background from the first moment | The most reliable start others report, and `devicectl` cannot ask for it. Jarvis would need a connection to the services of its own phone: a pairing file, and a VPN or the way without one that is two days old. The next step if the start by the icon fails (R1). |
| 15: looking for the disk image's test libraries and saying when they are missing | Whether iOS lets an app look there is not known. A runner that closes at once says the same. |
| 16, 17, 19 to 21: Jarvis mounts the disk image | The same connection, and Apple's signing server. Until then a restart may need a computer. |
| 24: silent audio in the runner | Agreed: only if S1 shows that iOS puts the runner to sleep. The runner's Info.plist is Xcode's; a change means signing it again. |
| 30: automation inside Jarvis itself | One app instead of two, and no key to hand over. But a crash or a full memory in the model would take the runner along, and it rests on more private calls. The plan if the runner app fails altogether. |
| Handing the key over by a URL of the runner's (first version of the research) | A URL goes to whichever app claims its scheme. A challenge afterwards cannot tell a thief from Jarvis, because the thief has the key by then. The launch environment reaches one app, named by its id. Its price, starting Jarvis again, is now paid only when Jarvis has no key. |
| A Keychain group that both apps share | It would save that one start too. But it hangs on an entitlement that every signing tool has to keep in both packages, and nobody has shown it for a runner's app. The way to go if R2 (a) fails. |

Point 18 is a rule for the workflows: the Xcode that builds the packages must not be newer than the disk image people can get (27.3 on 2026-12-24), or the runner may die at its start.

## 5. What is not proven, and the device spikes

Proven here:

- Rust, `core/jarvis-runner`: the handshake against known answers computed apart from this code, every length and kind of a refused frame, both keys, the launch key used twice or too late, expiry, a peer that does not know the key.
- Swift on Linux, over in-memory pipes with the real core channels: the server and the client (time limits, strangers on the port, a phone that is busy, a connection lost at every step), and the runner that starts by itself (leaving the front, order of the start, a kept key and a lost one, a running task left alone, a taken port, a port the system closed, an unknown installation, a permission iOS took away, the statuses, finding it again).
- `cargo check` for `aarch64-apple-ios`, and the Swift smoke test of the bindings.
- On a Mac: both apps compile for an iPhone with Xcode 26 and 27, unsigned, and their packages pass `Shell/scripts/check-packages.py`: right ids, signatures a signing tool can replace, no test libraries inside, search paths into the disk image.
- Simulator: `JarvisRunnerLoopbackTests` (both ends in one process).

Not proven:

- **Not run on a phone.** Nothing.
- Simulator, the two apps apart: `RunnerHandoverTests` and `Shell/scripts/runner-alone-sim.sh`. Their first run (iOS 27, 2026-12-24) failed: Jarvis called a runner it had no key for "Not running" instead of "Not started yet", and the runner ended at once because Xcode 27 no longer puts Apple's test libraries into it, which a simulator, unlike an iPhone, does not have either. On iOS 26.5 (Xcode 26.6) it ended too, without a line in its log; perhaps `lib_TestingInterop.dylib`, which that Xcode does not copy. The start now names the folders of all of them; the newest `ios` and `ios27` runs say whether that was all.

Device spikes, numbered R1 to R5 so they do not collide with PLAN.md's S1 to S8. The phone test (`docs/PHONE-TEST.md`) measures R1 but for the restart, R2 (a) and (d), and R3 by itself:

- **R1: starting and keeping the runner alive without a Mac.** A UI-test bundle is normally started by Xcode (`xcodebuild test`) and lives while that test runs. What is known from others (sources in `docs/spikes/S1-runner.md` and `docs/research/iphone/runner-alone.md`): a runner app without its own copy of Apple's test libraries can be started on its own while the developer disk image is mounted, also with a free Apple ID. It is then in front and has to get out of the way; the runner now does that by itself (section 4b). The open questions:
  - Does `JarvisRunner-Runner.app` start from its icon and by `devicectl` on this iPhone, and does it get to the background? Its log says when: "its first code runs", "leaving the front", "the test has begun" (Console on a Mac, the iPhone on the left, search for `JarvisRunner:`). It is written with `Logger`: since iOS 26 the log shows `<private>` for whatever `NSLog` writes.
  - How long does it live?
  - What survives a restart (the disk image may have to be mounted again)?
  - Measure each, and how many of a free Apple ID's three app slots are used.
- **R2: key provisioning.** What is built:
  - When Jarvis does not have the lasting key, the runner launches it with `JARVIS_RUNNER_KEY` (a launch key, base64) in the launch environment.
  - The app takes it into memory at launch (`ProvisionedRunnerKeySource`); both keep the lasting key that comes out of the first handshake in their own Keychains.
  
  To check:
  - (a) the launch environment reaches the app on a device;
  - (b) no other app can launch Jarvis with an environment (expected: only XCTest and debuggers can);
  - (c) whether the variable shows up on the iPhone too (its log, sysdiagnose, crash logs). It would change nothing: the key in it is used up;
  - (d) both Keychains work under a free signature: after closing and opening the runner, Jarvis stays as it was.
  
  Alternatives, if (a) fails:
  - a shared Keychain access group, or an App Group, between the app and `JarvisRunner-Runner` with a free Apple ID (both need entitlements; untested);
  - the app generates the key and the runner reads it from the app's UI. This was rejected: other UI readers could see it.
- **R3: does the runner survive the lock?** Things to measure with the screen off, and with a passcode lock:
  - whether the listener keeps accepting;
  - whether the connection survives;
  - whether the permission survives, also half an hour of lock and two hours without use (Jarvis says "Stopped by iOS" when it does not);
  - what `XCUITestPhoneRunner`'s lock judge reports.
  
  The protocol passes the lock state through. The driver's lock handling is unchanged.
- **R4: port choice and collision.** The fixed port is `JarvisRunnerDefaults.port` = 47831. To check:
  - whether another app can bind it first (expected: yes; the app then reports `unauthenticated` or unreachable, the safe outcome);
  - whether the listener can rebind after a crash;
  - whether a port collision with LoopCtrl (8300) or iCTRL (8200) is possible (no: different ports).
  
  A squatter blocks the Jarvis runner but cannot fool it. Making that recoverable (a port list, or a port chosen by the runner and passed with the key) is follow-up work, and needs the request expiry (section 4a), which now exists.
- **R6: loopback-only listener (device).** Check with a second device on the same Wi-Fi (and over USB networking) that nothing can connect to the runner's port from outside the phone, i.e. that `requiredLocalEndpoint` = `127.0.0.1` binds loopback only. The listener's `isLoopback` check stays as a second line either way.
- **R7: the key in Mac-side records (Mac).** Answered: XCTest writes the launch environment into the result bundle (compressed, so a plain search does not find it). Hence the launch key.
- **R5: simulator and CI.** Things to confirm:
  - `JarvisRunnerLoopbackTests` passes in `sim-qa.sh`;
  - the Jarvis scheme compiles `JarvisRunner` without running it (it is in the build list with `[test]` and absent from the test action);
  - `JarvisRunnerServeTests` skips if it is ever run without the variable.

## 6. Using it

Installing both apps and starting the runner: `docs/INSTALL.md`. Started, the runner goes to the background, serves on 127.0.0.1:47831 and opens Jarvis.

A fresh install uses this runner. Apps → Runner and model says where it stands (`RunnerReadiness`): connected, not started yet, not running, not answering, stuck, kept busy, not recognised, stopped by iOS; while it is missing there is a sentence on how to start it. While Jarvis is in front it looks again every 3 s, so a runner that comes up is found by itself. The other runner is under Endpoints.

For developers: the `JarvisRunner` scheme runs it from Xcode, on an iPhone or in the simulator.

If no key is set up, a run with the Jarvis runner does not start, and the app says why. It never falls back to the text runner.
