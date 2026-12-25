# The model on the phone: download, storage, screen: second wave, 2026-12-24

One reviewer attacked what landed on 24 December in this area, across the borders of the single crates and screens; a second reader ran or traced every finding, tried to refute it and added what was missed. The line numbers are of the state of about 21:00 UTC. Where the second reader corrects a fix, the correction counts.

| Id | Severity | Finding | State |
|---|---|---|---|
| LLM-1 | medium | A model download that is paused at 2.2 of 2.7 GB, or goes on with mobile data, begins again from nearly nothing | fixed in `0a8a0b53`: three pieces at a time in front, all of them to iOS when Jarvis leaves; without start dates one after the other (not tried on a phone). A pause that still costs more asks first |
| LLM-2 | low | A model that has just been installed is downloaded a second time (2.7 GB) if Jarvis ends at the wrong moment, while the screen says "Installed" | fixed in `0a8a0b53` |
| LLM-3 | low | When the server refuses one piece while Jarvis is suspended, the download stands still until the owner opens Jarvis | fixed in `0a8a0b53` |
| LLM-4 | low | A connection that breaks in the middle of every piece is tried for ever: the same megabytes again and again, nothing is kept, and the owner is never told | fixed in `0a8a0b53` |
| LLM-5 | low | The button "Wait for Wi-Fi" does not wait for Wi-Fi: it forgets the download | fixed in `0a8a0b53`, with words of their own for a hotspot and Low Data Mode |
| LLM-6 | low | The screen says the download servers learn nothing about the owner, but the requests also carry the phone's language | fixed in `0a8a0b53`; what a background session of iOS really sends was not seen |
| LLM-7 | medium | On 5G with "Allow More Data on 5G" a model download never begins, and Jarvis neither says why nor offers mobile data | fixed in `0a8a0b53` |

## LLM-1. A model download that is paused at 2.2 of 2.7 GB, or goes on with mobile data, begins again from nearly nothing

`Shell/Sources/JarvisKit/Model/OnDevice/ModelLibrary.swift:462`, medium

**Scenario.** 1. On Wi-Fi with 50 Mbit/s the owner touches Download at Qwen3.5 4B: 2,740,937,888 bytes, which is 41 pieces of 64 MiB, all handed to iOS at once.
2. Six minutes later the row says "Downloading · 2.2 GB of 2.7 GB".
3. They touch Pause, and later Continue. (The same happens when they leave the Wi-Fi and touch "Use mobile data", or close Jarvis in the App Switcher.)

**What happens.** The row goes from 2.2 GB to "Paused · 0 MB of 2.7 GB", and Continue fetches 2.7 GB again.

Both servers (huggingface.co and us.aws.cdn.hf.co, where the file lies) speak HTTP/2. There `httpMaximumConnectionsPerHost = 3` has no effect: the 41 pieces run side by side on one connection, so until shortly before the end not one of them is complete. Only complete pieces are kept. Pause cancels the others, and their bytes are lost.

"Use mobile data" asks for 2.7 GB although about 0.5 GB was missing. With less than 3.3 GB free it is refused for want of space (read, not run). A broken connection that iOS hands on to Jarvis costs the same.

**What should happen.** At most the pieces that are meant to run at one time are lost: three, about 200 MB. ModelDownloader.swift 27-29 says "Pieces at a time" and sets 3. ModelFiles.swift 73-79 promises "a finished piece stays, whatever happens to the others" and "little to fetch again after a pause". docs/ARCHITECTURE.md 727 says only the missing pieces are fetched after a drop, a pause or a restart.

**Proposed fix.** In `carryOut(.goOn)` hand over only the first three missing pieces while Jarvis is in front (`missing.prefix(3)` at line 462), and order `.goOn(id)` again after every finished piece that leaves some missing (after line 520). `ModelDownloadSession.start` already skips pieces that are running.

When Jarvis is about to leave the front, hand over all the rest (one call from the app's scene phase change), because only tasks iOS already holds go on while Jarvis is suspended. Pieces handed over then still run side by side, so a pause after a stay in the background can still cost more.

Request priorities do not help: the storage server ignored them when I measured. Until this is fixed, Pause and the question about mobile data should say how much has to be fetched again.

**Test.** N1 and N2 in (scratch copy) A model of 41 pieces; every running piece reports 80 % of its bytes. N1: Pause may lose at most three pieces, and Continue may fetch at most the rest plus three pieces. N2: the mobile data question names the rest, not the whole file. Both fail today.

**Trace.** Start: ModelLibrary.swift 454-465 gives every missing piece to the transfer; ModelDownloadSession.swift 34-55 makes one task per piece and resumes each; the limit of 3 is ModelDownloader.swift 29.

Pause: ModelLibrary 415-419, then 434-444, then ModelDownloadSession 57-63 (`task.cancel()`, nothing kept). ModelPorts.swift 144: "What an unfinished piece had is lost".

What counts as arrived: ModelFiles.swift 125-127 and ModelLibrary 821 count complete pieces only, while the row of a running download adds the parts (780-784). Mobile data and space: ModelLibrary 380-386.

Run on the frozen copy (2 tests, both failed, 3 issues): "41 pieces are handed over at once; the row said 32400 of 40500 bytes, after Pause it says 0"; "Continue fetches 40500 bytes again"; "32400 of 40500 bytes were there; the question names 40500 bytes of mobile data".

Apple on the property (https://developer.apple.com/documentation/foundation/urlsessionconfiguration/httpmaximumconnectionsperhost): "This property determines the maximum number of simultaneous HTTP/1.1 connections ... HTTP/2 and later run multiple requests over a single connection and thus ignore this property." Apple staff say the same about a background session whose queued files all download at once: https://developer.apple.com/forums/thread/73565.

Measured on 24 December 2026 from this machine, not from a phone: both servers negotiate h2. 41 ranges of 1 MiB, 64 MiB apart, on one connection: the first was complete after 0.77 s, the last after 0.84 s. With different priorities they still ended together.

Not known: how many tasks iOS 27 runs at once by itself. In https://developer.apple.com/forums/thread/700752 a background session with the limit 4 fetched up to 16 files at once after its servers moved to HTTP/2. With 16 of 41 pieces a pause would cost up to 1 GB instead of 2.2 GB.

No existing test shows the opposite: in ModelLibraryTests the pieces arrive one after the other. Still the same at 9fc390d (line 461 there).

**Second reader: confirmed, medium.** Traced: `carryOut(.goOn)` (ModelLibrary.swift 454-465) hands over every missing piece. ModelDownloadSession.swift 34-55 makes and resumes one task per piece. `pause` (415-419) goes through `halt` (435-444) to `stop` (ModelDownloadSession.swift 57-63), which cancels and keeps nothing. Only complete pieces count as arrived (ModelFiles.swift 125-127). The reviewer's N1 and N2 show this; I read their log and did not run them again. No existing test contradicts it: in ModelLibraryTests the pieces arrive one after the other.

The only guard would be `httpMaximumConnectionsPerHost = 3` (ModelDownloader.swift 29). Apple's documentation: HTTP/2 and later "ignore this property". I asked both servers myself and both answer over HTTP/2. Of 41 ranges on one connection, 4 ended between 0.27 and 0.49 s and the other 37 between 0.527 and 0.536 s, so they do end together.

Not known: how many of the 41 iOS runs at once. If all, the loss is the 2.2 GB of the title; if about 16, up to 1 GB. Correction to the evidence: the 16 files at once in Apple's forum thread 700752 were uploads, not downloads. Medium in both cases.

Relatives:
(a) My test S3 ((scratch copy)): at 80 %, "Use mobile data" is refused with "There is not enough free space", although the same touch would throw away the very bytes that take the room (384-386 count them as used).
(b) After a failed download the screen says "What has arrived is kept", but the unfinished parts are gone.
(c) The pieces are meant to be "well inside the hour" for which the storage address works (ModelFiles.swift 77-79). Side by side, all 41 run as long as the whole download, which is more than an hour on a line under 6 Mbit/s. If iOS goes on at that address after a break (not known), the answer is 403 and the part is thrown away (512-515).

**Second reader on the fix.** As proposed, with these corrections.
1. The library must be told whether Jarvis is in front, and must start with "no" (all pieces at once), because iOS also launches Jarvis in the background. In front: `missing.prefix(3)`, and `.goOn(id)` again after every finished piece.
2. Hand over the rest when the scene becomes inactive, not when it is already in the background: Apple starts transfers from the background only at its own discretion, and delays them. `transfer.start` is asynchronous, so hold a `beginBackgroundTask` until it has returned (BackgroundAdapters.swift 147-157 already uses one).
3. That helps only while Jarvis stays in front. The phone locks itself after 30 s to 5 min unless the owner switched that off, and 2.7 GB take 7 minutes at 50 Mbit/s. So give the pieces that are handed over an `earliestBeginDate` one after the other, by the speed measured so far. (iOS promises only "not sooner"; I have not tried it.) In any case Pause and the mobile data question should name the bytes that will be fetched again.
4. Room check at 384-386: for a download that is going on, count its unfinished parts as free.
5. Make the number at a time a parameter like `pieceBytes`: ModelLibraryTests expects all four pieces at once. docs/ARCHITECTURE.md 727 and 730 change with it.

## LLM-2. A model that has just been installed is downloaded a second time (2.7 GB) if Jarvis ends at the wrong moment, while the screen says "Installed"

`Shell/Sources/JarvisKit/Model/OnDevice/ModelLibrary.swift:289`, low

**Scenario.** 1. The owner downloads Qwen3.5 4B (2.74 GB) and has agreed to mobile data.
2. The last piece arrives while Jarvis is in the background. iOS wakes it, and it joins and checks the file.
3. Jarvis ends (iOS ends it, or the owner closes it in the App Switcher) between two steps of storing the model. Case a: after the file got its name (line 635) and before the list is saved (643), so the list still holds only the download. Case b: between the save at 643 and the one at 614, so the list holds the model as installed and the download as going on.
4. The owner opens Jarvis again.

**What happens.** Case b: `takeUp` tells every download that is not paused to go on, so all 41 pieces are asked for again at once. Case a: `recover` recognises the file and marks it installed but leaves the download in the list, and the next report about the network starts all 41 pieces.

Space is not checked, and mobile data is still allowed. The row says "Installed" with Delete and Use. Another model is refused with "Qwen3.5 4B is being downloaded. Pause it first: one model downloads at a time.", but there is no Pause button. Only after the owner deletes the working model does the row show the download with Cancel.

**What should happen.** Nothing is fetched. docs/ARCHITECTURE.md 732: "a kill at any moment loses at most unfinished pieces". Comment at ModelLibrary.swift 631-632: "Ended in between: `recover` finds the file at the next start."

**Proposed fix.** In `store`, before its `save()` at line 643, add `index.downloads[entry.id] = nil`, so that both facts are in one save. In `recover`, after line 318, drop `index.downloads[id]` too, delete its folder in `incoming` and order `.stop` for its run. Do the same in `takeUp`, after `adoptFiles()`, for any download whose id is installed (for lists already written as in case b).

**Test.** A1 (case a) and A2 (case b) in (scratch copy) Download to the end, write the list back as it was at that moment, then `reopened()`, `start()`, `network.become(.open)`. `transfer.started` must stay empty, the state must be `.installed`, and `download("other")` must answer `.started`. Both fail today.

**Trace.** Storing: `checked` 605-607 calls `store` 633-645 (rename 635, installed 641, save 643), then 612-614 remove the download and save again.

Next start, case b: `adoptFiles` 295-302 keeps the installed file; 289 orders `.goOn`; `carryOut` 454-465 starts the pieces. Its guard (455) looks at the download, at paused and at checking, not at installed.

Case a: `adoptFiles` 303-304 finds the file; 290 calls `recover` 311-327 (318 sets installed, nothing removes the download); `networkChanged` 481-486 orders `.goOn`.

Screen: `state(of:)` 817 answers `.installed` first, so ModelView.swift 436-448 shows no Cancel. `download` refuses this model at 372 and every other at 374-376.

Run on the frozen copy, the same two issues in both tests: "fetches 4 pieces of a model that is installed"; "another model gets the answer .refused("Small is being downloaded. Pause it first: one model downloads at a time.")".

The existing test for an end during storing stops before the rename. The window is only two synced writes long, so this is rare, but it costs gigabytes. Still the same at 9fc390d.

**Second reader: confirmed, low.** Traced both cases in ModelLibrary.swift. `store` renames the file (635) and saves while the download is still in the list (643); the download goes only at 612-614. At the next start `takeUp` orders `.goOn` for every download that is not paused (289). `recover` (311-327) never touches `index.downloads`, and the guard in `carryOut` (455) does not look at `installed`. The reviewer's A1 and A2 show it; I read their log.

Case a is worse than described: it needs no later report about the network. My tests S6 (a list of running tasks that takes 20 ms) and S7 (the real ModelDownloadSession over URLSession against a local server) both fail, in (scratch copy) All 4 pieces are asked for right at launch, before the file has been recognised. The network's first report is already waiting while `takeUp` is suspended at 282. With FakeTransfer, which answers on the spot, this does not happen (my S1 passes), so the existing suite cannot see it.

The second fetch ends by itself: the file is checked and stored over the same one. Low, because the window is only two synced writes. The price is 2.7 GB, on mobile data if that was agreed to once.

**Second reader on the fix.** As proposed: remove the download in the same save in `store`, and drop it in `recover` and, for installed ids, in `takeUp`, with its folder and a `.stop` for its run.

In addition move the loop of line 290 (`recover` for files without a record) before `listen()` at 278. Otherwise the pieces still start while the file is being read.

Test it with a transfer whose `running()` takes a moment (S6), not with FakeTransfer alone.

## LLM-3. When the server refuses one piece while Jarvis is suspended, the download stands still until the owner opens Jarvis

`Shell/Sources/JarvisKit/Model/OnDevice/ModelLibrary.swift:476`, low

**Scenario.** 1. In the evening, on Wi-Fi, the owner starts the 2.7 GB download and puts the phone away.
2. One of the 41 pieces is answered with an error, for example HTTP 429 or 500. The other 40 arrive.
3. All tasks have ended, so iOS wakes Jarvis in the background.

**What happens.** The refused piece is planned again in 2 seconds. Then the report comes that everything has been read, and `settle` returns within 100 ms, because it waits only for a file that is being checked. Jarvis tells iOS that it is done and is suspended before the 2 seconds are over. iOS holds no task any more that would wake Jarvis. In the morning the row says "Downloading · 2.7 GB of 2.7 GB", nothing runs, and no model is installed.

**What should happen.** The missing piece is asked for again before Jarvis says that it is done, so that iOS fetches it and wakes Jarvis once more. docs/ARCHITECTURE.md 730: the pieces "go on while Jarvis is suspended".

**Proposed fix.** Let `settle` (line 476) also wait while `retries` is not empty, and until the order that follows has reached the transfer (`transfer.start` has returned), inside the same 20 seconds. iOS then runs that piece when it finds a good moment, but it does run it and wakes Jarvis afterwards.

**Test.** D in (scratch copy) Three of four pieces arrive, `settle(within: .seconds(20))` begins, the last piece is answered with an error page, then `.caughtUp`. `settle` must not return before the last piece has been asked for again. Fails today.

**Trace.** Wake-up: JarvisAppDelegate.swift 13-16 calls AppModel+OnDeviceModel.swift 85-87, which calls `settle(within: .seconds(20))`.

In ModelLibrary.swift: `handle(.finished)` 512-514 calls `stopped` 532-555, which plans the next try after `retryDelays[0]` = 2 s (114, 545-555). `.caughtUp` 524-525 raises `catchUps`. The loop in `settle` 473-479 looks only at `catchUps` and `checking`, so it ends.

Run on the frozen copy: "iOS is told that Jarvis is done while piece 3 waits [2.0 seconds] to be asked for again".

The comment at 471-472 speaks of work that does not fit into the 20 seconds. Here nearly all of that time is unused. Still the same at 9fc390d (line 475 there).

**Second reader: confirmed, low.** Traced: JarvisAppDelegate.swift 13-16 waits for `settle`, and `settle` (ModelLibrary.swift 473-479) looks only at `catchUps` and `checking`. The refused piece goes through 512-515 to `stopped`, which puts the next try behind a pause of 2 s (545-555). Nothing else wakes Jarvis: the only background mode is audio (project.yml 115-116) and there is no BGTaskScheduler. The reviewer's D shows it; I read the log.

Limits: it does not happen when iOS had ended Jarvis, because the new process asks for what is missing at once (289). When the owner opens Jarvis the piece is fetched at once, so what is lost is time.

Relative, my test S4 (fails): a piece that ends while Jarvis believes there is no network it may use. `stopped` returns at 536 and plans nothing: "Jarvis says it is done; iOS holds 0 pieces, 0 tries are planned".

**Second reader on the fix.** Waiting for the planned try, as proposed, is not enough. The fourth and fifth pauses are 30 and 60 s and never fit into the 20 s, and in S4 no try is planned at all.

Instead, after `.caughtUp` and the check: for every download that is not paused, cancel the planned try and hand over what is missing at once, also without a network (iOS keeps a piece until its network is there). Return only when `transfer.start` has returned. `stopped` goes on counting, so five refusals in a row still end it.

One more step belongs to it. Pieces started in the background are at iOS's discretion (Apple's example: it may wait for power and Wi-Fi), and `start` leaves running pieces alone (ModelDownloadSession.swift 36). So when Jarvis comes to the front, stop pieces that were asked for in the background and have received nothing, and ask for them again. Otherwise the row can stand still while the owner watches.

## LLM-4. A connection that breaks in the middle of every piece is tried for ever: the same megabytes again and again, nothing is kept, and the owner is never told

`Shell/Sources/JarvisKit/Model/OnDevice/ModelLibrary.swift:503`, low

**Scenario.** 1. The owner starts the 2.7 GB download and agrees to mobile data.
2. A proxy or VPN on the way cuts every transfer after about 20 MB, or hands on bodies that are too short. A piece has 64 MiB.
3. Every running piece reports progress, breaks off, and its part is thrown away.

**What happens.** Each progress report that is higher than the last one clears the count of attempts that brought nothing. So `stopped` always sees attempt 0: a pause of 2 seconds, then all missing pieces from their start, without end. The row says "Downloading" all the time. Because all pieces run side by side (first finding), one round can cost hundreds of megabytes of mobile data.

**What should happen.** docs/ARCHITECTURE.md 729: "Five attempts in a row that bring nothing end it, with the reason; what arrived is kept."

**Proposed fix.** Delete line 503. A finished piece clears the count already (line 517).

**Test.** C in (scratch copy) Every round each piece reports 100 and 200 bytes, then all drop. After a few rounds the state must be `.failed`. It still tries after 12 rounds today.

**Trace.** `handle(.received)` 501-505 sets `fruitless[model] = nil` when the bytes grow. `handle(.stopped)` 521-523 calls `stopped` 532-555, where `attempt = fruitless[id] ?? 0` (537) is therefore always 0 and the end at 538-542 is never reached.

Run on the frozen copy: "after 12 attempts that left nothing on the disk it still tries, with pauses of [2.0 seconds, ... (12 times)]".

The existing test `keepsDropping` (ModelLibraryTests 398-429) lets the pieces drop without any progress, so it does not see this. iOS repeats many dropped background transfers by itself, so this concerns the breaks it hands on to Jarvis. Still the same at 9fc390d (line 502 there).

**Second reader: confirmed, low.** Traced in ModelLibrary.swift: `underway` is overwritten at 504 and not cleared by a break. So from the second report of every attempt on the bytes grow, and 503 clears the count. `stopped` then always sees attempt 0 (537) and never reaches the end at 538-542. The reviewer's C shows it; I read the log. The existing test `keepsDropping` (ModelLibraryTests.swift 398-429) breaks the pieces without any progress, so it does not contradict this.

Relative, my test S2 (fails): the same for a server that sends no parts (560-574). There every round begins the whole file at zero: after 12 rounds and 36,000 bytes for a file of 3,500 it still tries.

Low, because iOS repeats most breaks by itself and hands on only what it gives up. But where it happens, an owner who agreed to 2.7 GB of mobile data pays without end.

**Second reader on the fix.** Delete line 503, as proposed. A finished piece clears the count already (517), and `keepsDropping` still holds.

Do it together with the fix of the first finding. As long as all pieces run side by side, none is complete until shortly before the end, so five real breaks in one long download would then end it although it was getting on. With three at a time every finished piece clears the count.

## LLM-5. The button "Wait for Wi-Fi" does not wait for Wi-Fi: it forgets the download

`Shell/App/Jarvis/Views/ModelView.swift:46`, low

**Scenario.** 1. On mobile data the owner touches Download at Qwen3.5 4B.
2. The alert "Use mobile data?" offers "Download now" and "Wait for Wi-Fi".
3. They touch "Wait for Wi-Fi" and come home to their Wi-Fi an hour later.

**What happens.** The button only closes the alert. Nothing was recorded, the row says "Not installed", and nothing starts on the Wi-Fi. A task in the evening is refused with "No model is installed yet. Choose one in Control, On-device model."

**What should happen.** What the button says. The library can already do it: a download that is not paused and has no consent for mobile data shows "Waiting for Wi-Fi" and goes on when the network changes.

**Proposed fix.** Smallest: name the button "Not now". Better: let it record the download without consent (`mayUseLimitedNetwork = false`, past the return at ModelLibrary.swift 383), so that the row says "Waiting for Wi-Fi".

**Test.** Library on `.limited`: after the answer "wait" the state is `.downloading` with `waitsFor == .wifi`, and `network.become(.open)` starts the pieces. testMobileDataIsAskedForWithTheSize (ModelUITests.swift 105-118) taps the button and expects "Not installed", so it has to change with it.

**Trace.** ModelView.swift 40-49: `Button("Wait for Wi-Fi", role: .cancel) {}` has an empty action. AppModel+OnDeviceModel.swift 164-177 only sets the question. ModelLibrary.swift 383 returns `.asksForMobileData` before anything is recorded (388-396). `networkChanged` 481-488 looks only at `index.downloads`, which holds nothing for this model.

Read, not run (SwiftUI cannot be compiled here). The UI test shows that this behaviour was intended, but the button's words promise something else. Still the same at 9fc390d.

**Second reader: confirmed, low.** Read, not run (SwiftUI cannot be compiled here). The button's action is empty (ModelView.swift 46). `downloadModel` (AppModel+OnDeviceModel.swift 164-177) only sets the question. `download` returns at ModelLibrary.swift 383, before anything is recorded (388-396), and `networkChanged` (481-488) looks only at `index.downloads`. testMobileDataIsAskedForWithTheSize expects "Not installed" after the button, so the behaviour is intended and the words are wrong.

Relatives:
(a) A paused download, Continue on mobile data, "Wait for Wi-Fi": it stays paused, also once the Wi-Fi is there. The button is true only for a download that is going on already.
(b) On Wi-Fi in Low Data Mode the network also counts as limited (ModelDownloader.swift 66). The phone has its Wi-Fi then, so the button and the row's "Waiting for Wi-Fi" (ModelView.swift 327) are untrue.

**Second reader on the fix.** Take the better of the two proposals. The button records the download without consent and not paused, after the same room check as a normal start, and orders `.goOn`; the same for a paused download. Every request then forbids mobile data, and by Apple's documentation background sessions "always wait for connectivity". So iOS starts it on the Wi-Fi by itself, even while Jarvis is suspended, and the row says "Waiting for Wi-Fi" through `wait(of:)`. The UI test changes with it.

If that is too much now, name the button "Not now". Where Low Data Mode or a hotspot is the reason, the words should say so instead of "Wi-Fi".

## LLM-6. The screen says the download servers learn nothing about the owner, but the requests also carry the phone's language

`Shell/App/Jarvis/Platform/ModelDownloader.swift:31`, low

**Scenario.** 1. The phone is set to Danish.
2. The owner reads "Its servers see your internet address and which file you download, and nothing about you or your tasks." and touches Download.
3. 41 requests go to huggingface.co and on to the storage server.

**What happens.** URLSession adds an `Accept-Language` header made from the phone's language settings by itself (for example `da-DK,da;q=0.9`). The code replaces only `User-Agent`. One gap: the sources below are about URLSession in general. I found no capture from a background session, which is the kind used here.

**What should happen.** What the screen says (ModelView.swift 176) and docs/ARCHITECTURE.md 740: the servers see the internet address, the name "Jarvis" and which file is fetched. The comment at ModelDownloader.swift 32 says "Nothing about the owner goes along".

**Proposed fix.** Line 31: `configuration.httpAdditionalHeaders = ["User-Agent": "Jarvis", "Accept-Language": "en"]`.

**Test.** The headers of the download session name a fixed `Accept-Language`. This is app code that Linux does not compile, so either move the two headers into a constant in JarvisKit and check that, or let the simulator's own test server look at the request, which also closes the gap above.

**Trace.** ModelDownloader.swift 22-38 builds the configuration; 31 sets `User-Agent` only. ModelDownloadSession.swift 36-46 adds `Range` and `Accept-Encoding` to each request. `Accept-Language` appears nowhere in the code or the docs.

https://developer.apple.com/forums/thread/715744: a developer reports that URLSession puts `da-DK,da;q=0.9` into the header, and Apple staff answer that URLSession "does the right thing when you change the language for the system as a whole". I saw this thread only as a search excerpt; the page itself answered HTTP 429.

Read, not run. Still the same at 9fc390d.

**Second reader: plausible, low.** The code and the words are as reported: ModelDownloader.swift 31 sets only `User-Agent`, ModelDownloadSession.swift 36-46 adds `Range` and `Accept-Encoding`, and ModelView.swift 176 says "nothing about you or your tasks". docs/ARCHITECTURE.md 740 names only the address, the name "Jarvis" and the file.

In my test S7 the same class sent `accept-language: en` to my local server without being told to. That is the open-source Foundation on Linux, not iOS. Apple's forum thread 715744 says the same of URLSession on Apple's systems; I too saw only a search excerpt, because the page answers HTTP 429.

What a background session sends, whose requests another process makes, cannot be seen here and I found no capture of one. Hence plausible. Low, because the servers see the internet address anyway.

**Second reader on the fix.** As proposed: a fixed `Accept-Language` ("en") in `httpAdditionalHeaders`. It has to be a real value: developers report that nil or an empty one is ignored. Look at the headers once in the simulator against the tests' own server; that also settles what a background session sends.

# Found by the second reader

## LLM-7. On 5G with "Allow More Data on 5G" a model download never begins, and Jarvis neither says why nor offers mobile data

medium

Shell/App/Jarvis/Platform/ModelDownloader.swift:63-67, together with Shell/Sources/JarvisKit/Model/OnDevice/ModelDownloadSession.swift:41.

Scenario: 1. The iPhone is on 5G without Wi-Fi, and its Data Mode is "Allow More Data on 5G" (Apple: the default with some unlimited-data plans). 2. The owner touches Download at Qwen3.5 4B.

What happens: iOS treats this network as not expensive (WWDC21 session 10103: "indicating an inexpensive path, similar to Wi-Fi"). `kind(of:)` therefore says `.open`, so `download` (ModelLibrary.swift 383) asks nothing and records no consent. Every request then carries `allowsCellularAccess = false`, which by Apple's documentation "will never run over cellular". A background session does not fail in that case: background sessions "always wait for connectivity", and Apple's page names exactly this example. The row says "Downloading · 0 MB of 2.7 GB" for as long as there is no Wi-Fi. `waitsFor` is nil, so neither "Waiting for Wi-Fi" nor the button "Use mobile data" appears (ModelView.swift 421-428). The owner cannot agree to mobile data at all, and Pause and Continue change nothing. Every task is refused with "... is still being downloaded".

What should happen: the question with the size, as docs/ARCHITECTURE.md 725 promises for mobile data.

Fix: also answer `.limited` when the path runs over the mobile network, for example `|| (path.usesInterfaceType(.cellular) && !path.usesInterfaceType(.wifi))`. Put the decision into a small function in JarvisKit (satisfied, expensive, constrained, cellular) so that Linux can test it.

Traced through the code and Apple's documentation, not run on a phone. Not mentioned in docs/, and `kind(of:)` is the same in the newest state of the shared branch.

# Suspicions that turned out to be handled

- A model file swapped for another of the same size: the whole file is hashed before it is opened, and its number, size and date are compared right after.
- Cancel while the file is being checked: the check removes the folder when it returns, and the screen shows no button meanwhile.
- Continue right after Pause: stop and start are carried out in order.
- Two quick touches on Download: the same run, nothing is fetched twice; a second model is refused.
- Delete while a task is starting: whether the model is in use is checked again after it was let go.
- Delete by accident: a dialog asks first.
- File deleted while a load that was stopped still runs: the file no longer matches, so the load fails with a reason.
- Ended while the pieces are being joined: the file is cut back to whole pieces and joined again.
- An error page stored as a piece: status and size are checked, and the page is deleted.
- Pieces that finished while Jarvis was closed: they are read from the disk and not fetched twice.
- Jarvis closed in the App Switcher: the cancelled tasks count as a lost connection and are asked for again.
- A late or double report after Cancel or after installing: at most one stray piece stays until the next start, and newer commits delete it at once.
- An import that is cut off leaves only a part file, which is removed at the next start.
- The catalog changes with an update: a download of the old file is dropped, and an installed file keeps its own record.
- Stop in the moment before the engine's call: it is repeated every 20 ms until the call has ended, and it cannot hit the next call.
- Switching models during a task: the old model stays until the task ends, then goes; two models are never in memory together.
- Try it and a task at the same time: they run one after the other, and Try it has a Stop button.
- The idle timer racing a new task: the lease is checked again before the model is released.
- Memory and time for hashing 2.7 GB: a 1 MiB buffer on a thread of its own, never on the main actor.
- Before the first unlock after a restart: the screen names the problem and the list is read again later; an unreadable list deletes nothing.
- The models in the owner's backup: the folder is excluded.
- A full disk reported during the download: it stops at once with "this phone's storage is full", and complete pieces are kept.
- Mobile data without a yes: every request forbids mobile, expensive and constrained networks, and Cancel forgets an earlier yes.
- A server that sends more than the piece asked for: the transfer is cut off as soon as it announces that.
- Stop while a model loads: the load is stopped and the memory is given back.
- The phone falling asleep during loading: staying awake covers it.
- A model that is never given back after a failed or stopped task: the coordinator returns it on every way out.
- Installing a model changes the owner's choice: it does not.
- A foreign .gguf file in the folder: it is hashed and deleted; a link or a folder is not taken for a model.
- A model that answers rubbish or nothing: it is asked again a limited number of times, then the task ends with a sentence.
- A model that never answers: cut off after 180 seconds and asked at most twice more.
- A screen too long for the window: refused with a sentence before anything is computed.
- Apple's model blocked after some calls: the task ends with the sentence that the settings screen announces.
- Demo mode touching the real models: it has a folder of its own.
- The engine at 267b833: a cancelled or failed call leaves nothing behind for the next one.
- The engine at 267b833: text on a screen cannot become a control token of the model.
- The engine at 267b833: a damaged or foreign model file and a bad grammar give an error with a reason, not a crash.
