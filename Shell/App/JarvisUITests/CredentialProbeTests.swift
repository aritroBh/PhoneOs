import Foundation
import XCTest
import JarvisCore
import JarvisKit
#if canImport(StoreKitTest)
import StoreKitTest
#endif

/// How the screens of a sign-in really look on the simulator (docs/ARCHITECTURE.md, *Signing
/// in*): the bar above the keyboard with a saved password, a passkey or a code; "Save
/// password?"; passkeys in Safari; the Face ID and passcode prompt; Sign in with Apple; a
/// StoreKit purchase; Apple Pay. For every state a probe records the tree of the app in front,
/// of SpringBoard and of every other process that draws at that moment (found by comparing the
/// simulator's processes with those before the sheet), what Jarvis's own runner reports, and a
/// screenshot. Conventions: `Probe3Case` (a probe records; what cannot be brought up is a fact,
/// not a failure; every wait is bounded).
///
/// The only accounts used are made up (`alex@example.com`, `sam@example.com`), typed by the
/// probe into its own page on the simulator's loopback. The probes here press buttons Jarvis
/// never presses (Save Password, Continue on a passkey sheet): they are the owner's stand-in.
///
/// Face ID is enrolled at the start of a probe and removed at its end, so no other test sees
/// it. Started without `scripts/sim-qa.sh --sign-in-probes`, enrolment falls back to the test
/// process's own notification and Apple Pay and Sign in with Apple lack their entitlement.
final class CredentialProbeTests: Probe3Case {
    private static let firstUser = "alex@example.com"
    private static let secondUser = "sam@example.com"
    /// Made up, for the probe's own page; never written into a note or a fact.
    private static let firstPassword = "probe-first-4417"
    private static let secondPassword = "probe-second-8812"

    /// Processes that drew a sheet in an earlier probe: a service stays alive after its first
    /// sheet, so later probes would not find it as new.
    nonisolated(unsafe) private static var knownOwners: Set<String> = []

    /// The simulator's processes when the probe began.
    private var baseline: Set<SimulatorProcesses.Entry> = []

    // MARK: - Pages

    private static let style = """
    <meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
    <style>body { font: 18px -apple-system, sans-serif; margin: 16px; } input, button { font-size: 18px; margin: 4px 0; } input { width: 80%; }</style>
    """

    /// An ordinary sign-in form; the last line says how many characters each field holds.
    static let loginPage = """
    <!doctype html><html><head>\(style)<title>Acme sign in</title></head><body>
    <h1>Acme sign in</h1>
    <form method="post" action="/submit">
    <p><input id="u" name="username" type="text" autocomplete="username" aria-label="User name" placeholder="User name" autocapitalize="off" autocorrect="off" spellcheck="false" oninput="count()"></p>
    <p><input id="p" name="password" type="password" autocomplete="current-password" aria-label="Password" placeholder="Password" oninput="count()"></p>
    <p><button type="submit">Sign in</button></p>
    </form>
    <p id="filled">filled: 0 and 0 characters</p>
    <script>
    function count() { document.getElementById('filled').textContent = 'filled: ' + document.getElementById('u').value.length + ' and ' + document.getElementById('p').value.length + ' characters'; }
    </script></body></html>
    """

    /// A passkey is made and used by a press of a button; with `?bar` the page also offers it in
    /// the bar above the keyboard from the start (conditional mediation).
    static let passkeyPage = """
    <!doctype html><html><head>\(style)<title>Acme passkey</title></head><body>
    <h1>Acme passkey</h1>
    <p><button onclick="make()">Create the probe passkey</button></p>
    <p><button onclick="use('optional')">Use the probe passkey</button></p>
    <p><input id="u" type="text" autocomplete="username webauthn" aria-label="User name" placeholder="User name" autocapitalize="off" autocorrect="off" spellcheck="false"></p>
    <p id="result">passkey: idle</p>
    <script>
    const bytes = s => new TextEncoder().encode(s);
    const say = t => { document.getElementById('result').textContent = 'passkey: ' + t; };
    let waiting = null;
    async function make() {
      if (waiting) { waiting.abort(); waiting = null; }
      say('creating');
      try {
        const made = await navigator.credentials.create({ publicKey: {
          rp: { id: location.hostname, name: 'Acme' },
          user: { id: bytes('probe-user-1'), name: 'alex@example.com', displayName: 'Alex' },
          challenge: bytes('probe-challenge-0001'),
          pubKeyCredParams: [{ type: 'public-key', alg: -7 }, { type: 'public-key', alg: -257 }],
          authenticatorSelection: { authenticatorAttachment: 'platform', residentKey: 'required', userVerification: 'required' },
          timeout: 120000 } });
        say(made ? 'created' : 'nothing created');
      } catch (e) { say(e.name + ' ' + e.message); }
    }
    async function use(mediation) {
      if (waiting) { waiting.abort(); waiting = null; }
      const options = { publicKey: { challenge: bytes('probe-challenge-0002'), rpId: location.hostname, userVerification: 'required', timeout: 120000 } };
      if (mediation === 'conditional') { waiting = new AbortController(); options.mediation = 'conditional'; options.signal = waiting.signal; }
      say('asking ' + mediation);
      try {
        const got = await navigator.credentials.get(options);
        say(got ? 'signed in' : 'nothing given');
      } catch (e) { if (e.name !== 'AbortError') { say(e.name + ' ' + e.message); } }
    }
    if (location.search === '?bar') { use('conditional'); }
    </script></body></html>
    """

    static let codePage = """
    <!doctype html><html><head>\(style)<title>Acme code</title></head><body>
    <h1>Acme code</h1>
    <form method="post" action="/submit"><input id="c" name="code" type="text" inputmode="numeric" autocomplete="one-time-code" aria-label="Code" placeholder="Code" oninput="document.getElementById('filled').textContent = 'filled: ' + this.value.length + ' characters'"></form>
    <p id="filled">filled: 0 characters</p>
    </body></html>
    """

    // MARK: - Shared steps

    /// One state, seen from every process that may draw a part of it.
    private struct Sides {
        var front: RawElement?
        var board: RawElement?
        var others: [(id: String, tree: RawElement)] = []
    }

    @MainActor
    private func ready() async {
        note("Face ID: " + (await SimulatorFace.setEnrolled(true)))
        fact("Face ID is enrolled on the simulator: \(Self.yesNo(SimulatorFace.isEnrolled()))")
        baseline = Set(SimulatorProcesses.running())
        note("simulator processes when the probe began: \(baseline.count)")
    }

    @MainActor
    private func done(terminating ids: [String]) async {
        note("Face ID: " + (await SimulatorFace.setEnrolled(false)))
        await finish(terminating: ids)
    }

    /// The bundle ids that may draw a sheet now, besides the app in front and SpringBoard: a
    /// process that is new since the probe began, one XCUITest says is in the foreground, one
    /// the accessibility client names as active, and those that drew a sheet before.
    @MainActor
    private func drawers(besides frontId: String, _ slug: String) -> [String] {
        let running = SimulatorProcesses.running()
        let fresh = running.filter { !baseline.contains($0) }
        note("\(slug): processes that were not there when the probe began: " + (fresh.isEmpty ? "none" : fresh.map(\.text).joined(separator: ", ")))
        let active = FrontProcess.activeIds()
        note("\(slug): active applications by the accessibility client: \(active.ids.map { $0 ?? "?" }) (\(active.path))")
        // Without the process table: every app of the system, asked for its state.
        let known = running.isEmpty ? SimulatorProcesses.systemApps() : running.compactMap(\.bundleId)
        var states: [String] = []
        var found: [String] = []
        for id in Set(known).sorted() {
            let state = stateText(XCUIApplication(bundleIdentifier: id))
            // 4 runningForeground, 3 runningBackground, 2 runningBackgroundSuspended.
            if state == "4" { found.append(id) }
            if state != "1" { states.append("\(id)=\(state)") }
        }
        note("\(slug): application states (4 is in the foreground): \(states.joined(separator: ", "))")
        found += fresh.compactMap(\.bundleId).sorted()
        found += active.ids.compactMap { $0 }
        found += Self.knownOwners.sorted()
        // Neither the harness itself nor the engine processes of a page draw a sheet.
        let own = Bundle.main.bundleIdentifier ?? ""
        var out: [String] = []
        for id in found where !out.contains(id) && ![frontId, Self.springboardId, own].contains(id) && !id.hasPrefix("com.apple.WebKit") {
            out.append(id)
        }
        return out
    }

    /// Records one state from every side.
    @MainActor
    @discardableResult
    private func everywhere(_ front: XCUIApplication, _ frontId: String, _ slug: String, _ question: String) async -> Sides {
        var sides = Sides()
        sides.front = capture(front, frontId, slug, question)
        sides.board = capture(XCUIApplication(bundleIdentifier: Self.springboardId), Self.springboardId, "\(slug)-springboard",
                              "The same moment: what does SpringBoard's tree hold?")
        // At most this many further processes per state, so that a state stays within seconds.
        for id in drawers(besides: frontId, slug).prefix(6) {
            let app = XCUIApplication(bundleIdentifier: id)
            let short = id.split(separator: ".").last.map(String.init) ?? id
            if let tree = capture(app, id, "\(slug)-\(short)", "The same moment: does \(id) draw a part of it?"), !tree.children.isEmpty {
                sides.others.append((id: id, tree: tree))
            }
        }
        attachQuery(front, slug, "The same moment: what does XCUITest's query view of the app in front reach?")
        await runnerLook("\(slug)", slug)
        listedProcesses(slug)
        let parts = sides.others.map { "\($0.id) \($0.tree.count) nodes" }
        fact("\(slug): front \(frontId) \(sides.front?.count ?? 0) nodes, SpringBoard \(sides.board?.count ?? 0) nodes, others: \(parts.isEmpty ? "none" : parts.joined(separator: "; ")); the runner's top layer \(lastRunnerFront)")
        return sides
    }

    /// Waits until something new shows: a node with one of `labels` in the app in front, in
    /// SpringBoard or in a process that drew a sheet before, or a process that was not there.
    /// Then lets it settle. Returns what it saw.
    @MainActor
    @discardableResult
    private func awaitSheet(_ front: XCUIApplication, _ labels: [String], _ timeout: TimeInterval, _ what: String) async -> String {
        let before = Set(SimulatorProcesses.running())
        let predicate = NSPredicate(format: "label IN %@", labels)
        let deadline = Date().addingTimeInterval(timeout)
        var saw = "nothing new within \(timeout.compactText) s"
        search: while Date() < deadline {
            var places: [(String, XCUIApplication)] = [("the app in front", front), (Self.springboardId, XCUIApplication(bundleIdentifier: Self.springboardId))]
            places += Self.knownOwners.sorted().map { ($0, XCUIApplication(bundleIdentifier: $0)) }
            for (name, app) in places where existsNow(app.descendants(matching: .any).matching(predicate).firstMatch) {
                saw = "one of \(labels) in \(name)"
                break search
            }
            let fresh = SimulatorProcesses.running().filter { !before.contains($0) && $0.bundleId != nil && !($0.bundleId ?? "").hasPrefix("com.apple.WebKit") }
            if !fresh.isEmpty {
                saw = "a new process: " + fresh.map(\.text).joined(separator: ", ")
                break
            }
            await pause(0.3)
        }
        note("\(what): \(saw)")
        // The sheet is still moving when its process or first label shows.
        await pause(1.5)
        return saw
    }

    /// Presses the first of `labels` that some process of `sides` shows (a button first, then
    /// any node), by a query in that process, at the frame the query gives. Returns the owner.
    @MainActor
    @discardableResult
    private func press(_ labels: [String], in sides: Sides, _ front: XCUIApplication, _ frontId: String, _ what: String) async -> String? {
        var places: [(id: String, tree: RawElement, app: XCUIApplication)] = []
        for other in sides.others { places.append((other.id, other.tree, XCUIApplication(bundleIdentifier: other.id))) }
        if let tree = sides.board { places.append((Self.springboardId, tree, XCUIApplication(bundleIdentifier: Self.springboardId))) }
        if let tree = sides.front { places.append((frontId, tree, front)) }
        for label in labels {
            for place in places {
                let hits = Self.hits(place.tree) { $0.label == label && Self.onScreen($0.frame, Rect(x: 0, y: 0, width: 2_000, height: 3_000)) }
                guard let hit = hits.first(where: { $0.element.elementType == XCUIElementTypeCode.button }) ?? hits.first else { continue }
                note("\(what): \"\(label)\" is in \(place.id): " + Self.describe(hit, screen: place.tree.frame))
                let element = place.app.descendants(matching: .any).matching(NSPredicate(format: "label == %@ AND elementType == %lu", label, hit.element.elementType)).firstMatch
                guard let frame = queryFrame(element), frame.width > 0, frame.height > 0 else {
                    note("\(what): no frame by query for \"\(label)\" in \(place.id)")
                    continue
                }
                let snapshot = Self.rectText(hit.element.frame)
                fact("\(what): \"\(label)\" in \(place.id), snapshot frame \(snapshot), query frame \(Self.frameText(frame))")
                if place.id != frontId, place.id != Self.springboardId { Self.knownOwners.insert(place.id) }
                tapThroughSpringBoard(frame, what)
                await pause(1)
                return place.id
            }
        }
        note("\(what): none of \(labels) in any tree of this state; nothing pressed")
        return nil
    }

    /// Takes whatever is up down again: the first of the leaving buttons any process shows.
    @MainActor
    private func leave(_ front: XCUIApplication, _ frontId: String, _ slug: String) async {
        var sides = Sides()
        sides.front = snapshotTree(front, frontId)
        sides.board = snapshotTree(XCUIApplication(bundleIdentifier: Self.springboardId), Self.springboardId)
        for id in drawers(besides: frontId, slug).prefix(6) {
            if let tree = snapshotTree(XCUIApplication(bundleIdentifier: id), id) { sides.others.append((id: id, tree: tree)) }
        }
        await press(["Cancel", "Not Now", "Close", "close", "Done", "OK", "Dismiss"], in: sides, front, frontId, "leave \(slug)")
        await pause(1)
        // Closed: does the runner see that, or does the process of the sheet still count as in front?
        await runnerLook("\(slug), left", slug.lowercased().replacingOccurrences(of: " ", with: "-") + "-left")
        listedProcesses("\(slug), left")
        fact("\(slug), left: the runner's top layer \(lastRunnerFront)")
    }

    /// The processes whose sheets are the owner's (the core's list), as the runner asks for them:
    /// the application state of each, and its windows when it is in the foreground.
    @MainActor
    private func listedProcesses(_ moment: String) {
        let rows = systemSheetProcesses().map { id -> String in
            let app = XCUIApplication(bundleIdentifier: id)
            let state = stateText(app)
            guard state == "4" else { return "\(id)=\(state)" }
            var windows = 0
            tolerant("count the windows of \(id)") { windows = app.windows.count }
            return "\(id)=4 with \(windows) windows"
        }
        fact("\(moment): the listed processes: \(rows.joined(separator: ", "))")
    }

    /// The nodes in and around the bar above the keyboard, as facts: what a saved password, a
    /// passkey or a code looks like there, where it sits and under which containers.
    @MainActor
    private func barFacts(_ tree: RawElement?, _ what: String) {
        guard let tree else {
            fact("\(what): no tree")
            return
        }
        let keyboard = Self.hits(tree) { $0.elementType == XCUIElementTypeCode.keyboard }.first?.element
        let assistant = Self.hits(tree) { $0.identifier == "SystemInputAssistantView" }
        let host = Self.hits(tree) { $0.identifier == "inputView" }.first?.element
        let keyboardText = keyboard.map { Self.rectText($0.frame) } ?? "none"
        let hostText = host.map { Self.rectText($0.frame) } ?? "none"
        let assistantText = assistant.map { Self.rectText($0.element.frame) }.joined(separator: ", ")
        fact("\(what): Keyboard \(keyboardText), input host \(hostText), SystemInputAssistantView \(assistantText.isEmpty ? "none" : assistantText)")
        for (index, bar) in assistant.enumerated() {
            let inside = Self.hits(bar.element) { !$0.label.isEmpty || !$0.identifier.isEmpty || !($0.value ?? "").isEmpty }
            let rows = inside.map { "\(Self.brief($0.element)) \(Self.rectText($0.element.frame))" }
            fact("\(what): inside assistant view \(index + 1) (ancestors \(Self.ancestry(bar, 6))): " + (rows.isEmpty ? "nothing named" : rows.joined(separator: "; ")))
        }
        let top = keyboard.map { $0.frame.y } ?? tree.frame.y + tree.frame.height
        let near = Self.hits(tree) { e in
            !e.label.isEmpty && e.frame.height > 0 && e.frame.height < 80
                && e.frame.y + e.frame.height <= top + 4 && e.frame.y >= top - 130
        }
        let nearText = near.map { "\(Self.brief($0.element)) \(Self.rectText($0.element.frame)) under \(Self.ancestry($0, 4))" }
        fact("\(what): named nodes within 130 pt above the keyboard: " + (nearText.isEmpty ? "none" : nearText.joined(separator: "; ")))
    }

    @MainActor
    private func openPage(_ server: Probe3Server, _ path: String, _ heading: String) async -> XCUIApplication? {
        // A passkey needs a host name (an address is refused), and a saved password is kept for
        // the host: `localhost`, not 127.0.0.1.
        await openInSafari("http://localhost:\(server.port)\(path)", waitFor: heading)
    }

    @MainActor
    private func startServer() -> Probe3Server? {
        do {
            return try Probe3Server(page: Self.loginPage, pages: ["/passkey": Self.passkeyPage, "/code": Self.codePage])
        } catch {
            note("the local test server did not start: \(error)")
            return nil
        }
    }

    /// Taps a text field and waits for the keyboard.
    @MainActor
    @discardableResult
    private func focus(_ app: XCUIApplication, _ field: XCUIElement, _ what: String) async -> Bool {
        guard waitFor(field, what, 8) else { return false }
        tolerant("tap \(what)") { field.tap() }
        var up = false
        tolerant("wait for the keyboard") { up = app.keyboards.firstMatch.waitForExistence(timeout: 5) }
        await pause(1.2)
        note("\(what): the keyboard is up: \(Self.yesNo(up))")
        return up
    }

    /// The page's or the app's own count of the characters its fields hold.
    @MainActor
    private func filled(_ app: XCUIApplication) -> String {
        labelNow(Self.node(in: app, containing: "filled:"))
    }

    /// Fills and sends the sign-in form the way a person would.
    @MainActor
    private func signIn(_ safari: XCUIApplication, _ user: String, _ password: String) async -> Bool {
        guard await focus(safari, safari.textFields["User name"].firstMatch, "the user name field") else { return false }
        tolerant("type the user name") { safari.typeText(user) }
        guard await focus(safari, safari.secureTextFields["Password"].firstMatch, "the password field") else { return false }
        tolerant("type the password") { safari.typeText(password) }
        note("after typing, \(filled(safari))")
        tolerant("send the form") { safari.typeText("\n") }
        return true
    }

    private static let saveLabels = ["Save Password", "Save", "Update Password", "Not Now", "Never for This Website"]

    // MARK: - C1: before anything is saved, then "Save password?"

    @MainActor
    func testC01_SafariSavePassword() async throws {
        executionTimeAllowance = 420
        begin("c01-safari-save", "In Safari on a local page: what is above the keyboard for a user name and a password before anything is saved; who draws \"Save password?\" after a sign-in form was sent, with what texts and buttons?")
        let reason = await probeSave()
        await done(terminating: [Self.safariId])
        if let reason { throw XCTSkip(reason) }
    }

    @MainActor
    private func probeSave() async -> String? {
        await ready()
        let apps = SimulatorProcesses.systemApps()
        note("apps of this system (\(apps.count)): \(apps.joined(separator: ", "))")
        guard let server = startServer() else { return "the local test server did not start" }
        defer { server.stop() }
        guard let safari = await openPage(server, "/login", "Acme sign in") else { return "Safari did not open the page" }
        if await focus(safari, safari.textFields["User name"].firstMatch, "the user name field") {
            let sides = await everywhere(safari, Self.safariId, "bar-username-empty", "The user name field of a sign-in form has focus, no password is saved: what is above the keyboard, in whose tree?")
            barFacts(sides.front, "user name, nothing saved")
        }
        if await focus(safari, safari.secureTextFields["Password"].firstMatch, "the password field") {
            let sides = await everywhere(safari, Self.safariId, "bar-password-empty", "The password field has focus, no password is saved: what is above the keyboard?")
            barFacts(sides.front, "password, nothing saved")
        }
        guard await signIn(safari, Self.firstUser, Self.firstPassword) else { return "the form could not be filled" }
        await awaitSheet(safari, Self.saveLabels, 12, "after sending the form")
        note("the server got \(server.submissions.count) form(s)")
        let sides = await everywhere(safari, Self.safariId, "save-prompt", "A sign-in form was sent: who asks whether to save the password, as what, with what buttons?")
        let owner = await press(["Save Password", "Save"], in: sides, safari, Self.safariId, "save the password")
        fact("\"Save password?\" is drawn by \(owner ?? "nobody (it did not come up)")")
        await everywhere(safari, Self.safariId, "after-save", "Save was pressed: is anything more asked?")
        return nil
    }

    // MARK: - C2: signing in with the saved password

    @MainActor
    func testC02_SafariFillPassword() async throws {
        executionTimeAllowance = 480
        begin("c02-safari-fill", "In Safari with one saved password: what does the suggestion above the keyboard look like, what comes up when it is pressed (Face ID, whose process), and what does the tree hold after the fill?")
        let reason = await probeFill()
        await done(terminating: [Self.safariId])
        if let reason { throw XCTSkip(reason) }
    }

    @MainActor
    private func probeFill() async -> String? {
        await ready()
        guard let server = startServer() else { return "the local test server did not start" }
        defer { server.stop() }
        guard let safari = await openPage(server, "/login", "Acme sign in") else { return "Safari did not open the page" }
        guard await focus(safari, safari.textFields["User name"].firstMatch, "the user name field") else { return "no keyboard on the user name field" }
        let bar = await everywhere(safari, Self.safariId, "bar-username", "The user name field has focus and a password is saved for this host: where is the suggestion, with what label, under which containers?")
        barFacts(bar.front, "user name, one saved password")
        guard await pressSuggestion(Self.firstUser, bar, safari, Self.safariId) else {
            return "no suggestion naming the saved user was in any tree (see the bar facts)"
        }
        await awaitSheet(safari, ["Face ID", "Cancel", "Use Passcode", "Enter Passcode"], 8, "after pressing the suggestion")
        await everywhere(safari, Self.safariId, "fill-asking", "The suggestion was pressed: who asks for Face ID, and what does the page's tree hold meanwhile?")
        note("while asking, \(filled(safari))")
        note("another face: " + (await SimulatorFace.show(matching: false)))
        await pause(1.5)
        await everywhere(safari, Self.safariId, "fill-refused", "A face that does not match was shown: what is asked now?")
        note("the enrolled face: " + (await SimulatorFace.show(matching: true)))
        let deadline = Date().addingTimeInterval(8)
        while filled(safari).contains("filled: 0 and 0"), Date() < deadline { await pause(0.4) }
        let after = await everywhere(safari, Self.safariId, "filled", "After the enrolled face: which fields hold what in the tree (the user name, bullets)?")
        fact("after the enrolled face the page says \"\(filled(safari))\"")
        report(after.front, "text inputs after the fill", Self.isType([XCUIElementTypeCode.textField, XCUIElementTypeCode.secureTextField]))
        barFacts(after.front, "after the fill")

        // The password field on a fresh page, and the button that opens every saved password.
        guard let again = await openPage(server, "/login?again", "Acme sign in") else { return nil }
        if await focus(again, again.secureTextFields["Password"].firstMatch, "the password field") {
            let second = await everywhere(again, Self.safariId, "bar-password", "The password field has focus and a password is saved: what is above the keyboard?")
            barFacts(second.front, "password, one saved password")
            await press(["Passwords", "AutoFill Password", "Password AutoFill", "Passwords…"], in: second, again, Self.safariId, "open the saved passwords")
            await awaitSheet(again, ["Cancel", "Search", "Passwords", "Face ID"], 8, "after the Passwords button")
            await everywhere(again, Self.safariId, "passwords-asking", "The Passwords button was pressed: what comes up, whose process?")
            note("the enrolled face: " + (await SimulatorFace.show(matching: true)))
            await pause(2)
            await everywhere(again, Self.safariId, "passwords-list", "After the enrolled face: the list of saved passwords, whose process?")
            await leave(again, Self.safariId, "the saved passwords")
        }
        return nil
    }

    /// Presses the bar's suggestion that names `user` (its label holds the name).
    @MainActor
    private func pressSuggestion(_ user: String, _ sides: Sides, _ front: XCUIApplication, _ frontId: String) async -> Bool {
        var places: [(id: String, tree: RawElement, app: XCUIApplication)] = []
        if let tree = sides.front { places.append((frontId, tree, front)) }
        for other in sides.others { places.append((other.id, other.tree, XCUIApplication(bundleIdentifier: other.id))) }
        for place in places {
            let hits = report(place.tree, "nodes naming the saved user in \(place.id)", Self.mentions(user))
            for hit in hits where hit.element.frame.width > 0 {
                let label = hit.element.label
                guard !label.isEmpty else { continue }
                let element = place.app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
                guard let frame = queryFrame(element), frame.width > 0 else { continue }
                fact("the suggestion is in \(place.id): \(Self.describe(hit, screen: place.tree.frame)); query frame \(Self.frameText(frame))")
                tapThroughSpringBoard(frame, "press the suggestion")
                await pause(0.5)
                return true
            }
        }
        return false
    }

    // MARK: - C3: two accounts, and a changed password

    @MainActor
    func testC03_SafariTwoAccounts() async throws {
        executionTimeAllowance = 480
        begin("c03-safari-two", "In Safari with two saved passwords for one page: does the bar show both, one, or a way to choose; and who asks whether to update a password that was typed differently?")
        let reason = await probeTwo()
        await done(terminating: [Self.safariId])
        if let reason { throw XCTSkip(reason) }
    }

    @MainActor
    private func probeTwo() async -> String? {
        await ready()
        guard let server = startServer() else { return "the local test server did not start" }
        defer { server.stop() }
        guard let safari = await openPage(server, "/login", "Acme sign in") else { return "Safari did not open the page" }
        guard await signIn(safari, Self.secondUser, Self.secondPassword) else { return "the form could not be filled" }
        await awaitSheet(safari, Self.saveLabels, 12, "after sending the second account")
        let save = await everywhere(safari, Self.safariId, "save-second", "A second account was sent: what is asked?")
        await press(["Save Password", "Save"], in: save, safari, Self.safariId, "save the second password")
        guard let again = await openPage(server, "/login?two", "Acme sign in") else { return "Safari did not open the page again" }
        if await focus(again, again.textFields["User name"].firstMatch, "the user name field") {
            let bar = await everywhere(again, Self.safariId, "bar-two", "Two passwords are saved for this host: what is above the keyboard?")
            barFacts(bar.front, "user name, two saved passwords")
        }
        guard await signIn(again, Self.firstUser, Self.secondPassword) else { return nil }
        await awaitSheet(again, Self.saveLabels, 12, "after sending another password for the first account")
        let update = await everywhere(again, Self.safariId, "update-prompt", "Another password was sent for a saved account: who asks whether to update it, with what buttons?")
        await press(["Not Now", "Cancel"], in: update, again, Self.safariId, "leave the password as it is")
        return nil
    }

    // MARK: - C4: passkeys in Safari

    @MainActor
    func testC04_SafariPasskey() async throws {
        executionTimeAllowance = 480
        begin("c04-safari-passkey", "In Safari on localhost: whose process draws the sheet that creates a passkey and the one that uses it, with what texts and buttons; what asks for Face ID; how does a passkey look above the keyboard?")
        let reason = await probePasskey()
        await done(terminating: [Self.safariId])
        if let reason { throw XCTSkip(reason) }
    }

    @MainActor
    private func passkeyResult(_ safari: XCUIApplication) -> String {
        labelNow(Self.node(in: safari, containing: "passkey:"))
    }

    @MainActor
    private func probePasskey() async -> String? {
        await ready()
        guard let server = startServer() else { return "the local test server did not start" }
        defer { server.stop() }
        guard let safari = await openPage(server, "/passkey", "Acme passkey") else { return "Safari did not open the page" }
        let labels = ["Continue", "Cancel", "Sign In", "Save", "Create", "Face ID", "Other Sign-In Options", "Close"]

        tapFirstButton(safari, ["Create the probe passkey"], "ask for a new passkey")
        await awaitSheet(safari, labels, 10, "after asking for a new passkey")
        let create = await everywhere(safari, Self.safariId, "passkey-create", "A page asks for a new passkey: whose process draws the sheet, with what texts and buttons?")
        note("the page says \(passkeyResult(safari))")
        await press(["Continue", "Create", "Save", "Create Passkey"], in: create, safari, Self.safariId, "go on with the new passkey")
        await pause(1.5)
        await everywhere(safari, Self.safariId, "passkey-create-asking", "Continue was pressed: who asks for Face ID, and is the sheet still there?")
        note("the enrolled face: " + (await SimulatorFace.show(matching: true)))
        await waitForPage(safari, notContaining: "creating", 10)
        fact("after the enrolled face the page says \"\(passkeyResult(safari))\"")
        await everywhere(safari, Self.safariId, "passkey-created", "After the face: is anything left of the sheet?")

        tapFirstButton(safari, ["Use the probe passkey"], "ask for the passkey")
        await awaitSheet(safari, labels, 10, "after asking for the passkey")
        let use = await everywhere(safari, Self.safariId, "passkey-use", "A page asks for a passkey: whose process draws the sheet, how does it name the account and the site?")
        await press(["Continue", "Sign In"], in: use, safari, Self.safariId, "go on with the passkey")
        await pause(1.5)
        note("another face: " + (await SimulatorFace.show(matching: false)))
        await pause(1.5)
        await everywhere(safari, Self.safariId, "passkey-refused", "Another face was shown: what is asked now?")
        note("the enrolled face: " + (await SimulatorFace.show(matching: true)))
        await waitForPage(safari, notContaining: "asking", 10)
        fact("after the enrolled face the page says \"\(passkeyResult(safari))\"")
        if passkeyResult(safari).contains("asking") { await leave(safari, Self.safariId, "the passkey sheet") }

        guard let bar = await openPage(server, "/passkey?bar", "Acme passkey") else { return nil }
        if await focus(bar, bar.textFields["User name"].firstMatch, "the user name field that takes a passkey") {
            let sides = await everywhere(bar, Self.safariId, "bar-passkey", "A page offers its passkey above the keyboard: what does the suggestion look like?")
            barFacts(sides.front, "user name with a passkey")
        }
        return nil
    }

    @MainActor
    private func waitForPage(_ safari: XCUIApplication, notContaining text: String, _ timeout: TimeInterval) async {
        let deadline = Date().addingTimeInterval(timeout)
        while passkeyResult(safari).contains(text), Date() < deadline { await pause(0.4) }
    }

    // MARK: - C5: the app's own fields

    @MainActor
    func testC05_AppFields() async throws {
        executionTimeAllowance = 420
        begin("c05-app-fields", "In an app with no web site of its own: what is above the keyboard for a user name, a password, a new password and a one-time code; what does the Passwords button open, and whose process draws it?")
        let reason = await probeAppFields()
        await done(terminating: [])
        if let reason { throw XCTSkip(reason) }
    }

    /// Opens the Playground's "Sign-in probes" row, then the screen `id`.
    @MainActor
    private func openCredentials(_ app: XCUIApplication, _ id: String) async -> Bool {
        let entry = app.buttons["playground.credentials"].firstMatch
        guard waitFor(entry, "the Playground's Sign-in probes row", 10) else { return false }
        tolerant("open Sign-in probes") { entry.tap() }
        let row = app.buttons[id].firstMatch
        guard waitFor(row, "the \(id) row", 5) else { return false }
        tolerant("open \(id)") { row.tap() }
        await pause(1)
        return true
    }

    @MainActor
    private func probeAppFields() async -> String? {
        await ready()
        var app = launchPlayground()
        guard await openCredentials(app, "credentials.signIn") else { return "the sign-in screen was not reached" }
        if await focus(app, app.textFields["credentials.username"].firstMatch, "the app's user name field") {
            let sides = await everywhere(app, Self.appBundleId, "app-username", "An app's user name field has focus: what is above the keyboard?")
            barFacts(sides.front, "app, user name")
        }
        if await focus(app, app.secureTextFields["credentials.password"].firstMatch, "the app's password field") {
            let sides = await everywhere(app, Self.appBundleId, "app-password", "An app's password field has focus: what is above the keyboard?")
            barFacts(sides.front, "app, password")
            await press(["Passwords", "AutoFill Password", "Password AutoFill"], in: sides, app, Self.appBundleId, "open the saved passwords")
            await awaitSheet(app, ["Cancel", "Search", "Face ID"], 8, "after the Passwords button")
            await everywhere(app, Self.appBundleId, "app-passwords-asking", "The Passwords button was pressed in an app: what comes up, whose process?")
            note("the enrolled face: " + (await SimulatorFace.show(matching: true)))
            await pause(2)
            let list = await everywhere(app, Self.appBundleId, "app-passwords-list", "After the enrolled face: the list of saved passwords")
            await press([Self.firstUser], in: list, app, Self.appBundleId, "choose the first account")
            await pause(1.5)
            fact("after choosing an account the app says \"\(filled(app))\"")
            await everywhere(app, Self.appBundleId, "app-filled", "An account was chosen: what do the app's fields hold in the tree?")
            if existsNow(app.buttons["Cancel"].firstMatch) { await leave(app, Self.appBundleId, "the saved passwords") }
        }
        for (screen, field, slug) in [("credentials.signUp", "credentials.password", "new-password"), ("credentials.code", "credentials.code.field", "code")] {
            app = launchPlayground()
            guard await openCredentials(app, screen) else { continue }
            let element = app.descendants(matching: .any).matching(identifier: field).firstMatch
            if await focus(app, element, "the app's \(slug) field") {
                let sides = await everywhere(app, Self.appBundleId, "app-\(slug)", "An app's \(slug) field has focus: what is above the keyboard, and does anything else come up?")
                barFacts(sides.front, "app, \(slug)")
            }
        }
        return nil
    }

    // MARK: - C6: a one-time code

    @MainActor
    func testC06_OneTimeCode() async throws {
        executionTimeAllowance = 420
        begin("c06-code", "Can the simulator be given a one-time code: does a message with a code in Messages, or a verification code set up for a saved password, show above the keyboard of a code field, and how?")
        let reason = await probeCode()
        await done(terminating: [Self.safariId, "com.apple.MobileSMS", "com.apple.Passwords"])
        if let reason { throw XCTSkip(reason) }
    }

    @MainActor
    private func probeCode() async -> String? {
        await ready()
        // 1. Messages: the simulator has two conversations that echo each other.
        await SystemAppAgentTests.startOnHomeScreen(terminating: [])
        if let messages = await bringForward("com.apple.MobileSMS", icon: "Messages") {
            await pause(1.5)
            for _ in 0..<2 where tapFirstButton(messages, ["Continue", "Not Now"], "close a Messages first-launch screen") != nil { await pause(1.5) }
            let list = capture(messages, "com.apple.MobileSMS", "messages-list", "Messages' list: which conversations are there?")
            let names = ["John Appleseed", "Kate Bell"].filter { name in list.map { !Self.hits($0, Self.mentions(name)).isEmpty } ?? false }
            note("conversations found: \(names)")
            if let name = names.first {
                tolerant("open the conversation with \(name)") { Self.node(in: messages, containing: name).tap() }
                await pause(1.5)
                let body = messages.textViews.firstMatch
                let field = existsNow(body) ? body : messages.textFields.firstMatch
                if await focus(messages, field, "the message field") {
                    tolerant("write the code") { messages.typeText("Your Acme code is 482913. Do not share it.") }
                    let send = messages.buttons.matching(NSPredicate(format: "identifier CONTAINS[c] 'send' OR label CONTAINS[c] 'send'")).firstMatch
                    tolerant("send it to the simulator's own conversation") { if send.exists { send.tap() } }
                    await pause(2)
                    capture(messages, "com.apple.MobileSMS", "messages-sent", "The code was sent inside the simulator: does it come back as a received message?")
                }
            }
        }
        // 2. A verification code for the saved password, through its set-up link.
        if let url = URL(string: "otpauth://totp/localhost:\(Self.firstUser)?secret=JBSWY3DPEHPK3PXP&issuer=localhost") {
            let front = XCUIApplication(bundleIdentifier: "com.apple.Passwords")
            tolerant("open the verification code's set-up link") { XCUIDevice.shared.system.open(url) }
            await awaitSheet(front, ["Cancel", "Add Verification Code", "Set Up", "Continue", "localhost"], 8, "after the set-up link")
            note("the enrolled face: " + (await SimulatorFace.show(matching: true)))
            await pause(1.5)
            let sides = await everywhere(front, "com.apple.Passwords", "otp-setup", "A verification code's set-up link was opened: what does the Passwords app show?")
            await press(["localhost", "Add Verification Code", "Continue"], in: sides, front, "com.apple.Passwords", "add the code to the saved password")
            await pause(1.5)
            await everywhere(front, "com.apple.Passwords", "otp-added", "After choosing the saved password")
        }
        // 3. The code fields.
        guard let server = startServer() else { return "the local test server did not start" }
        defer { server.stop() }
        if let safari = await openPage(server, "/code", "Acme code"), await focus(safari, safari.textFields["Code"].firstMatch, "the page's code field") {
            let sides = await everywhere(safari, Self.safariId, "bar-code", "A page's one-time code field has focus: is a code offered above the keyboard, with what label?")
            barFacts(sides.front, "code in Safari")
        }
        let app = launchPlayground()
        if await openCredentials(app, "credentials.code"), await focus(app, app.textFields["credentials.code.field"].firstMatch, "the app's code field") {
            let sides = await everywhere(app, Self.appBundleId, "app-bar-code", "An app's one-time code field has focus: is a code offered above the keyboard, with what label?")
            barFacts(sides.front, "code in an app")
        }
        return nil
    }

    // MARK: - C7: the Face ID and passcode prompt

    @MainActor
    func testC07_FaceIDPrompt() async throws {
        executionTimeAllowance = 420
        begin("c07-face-id", "An app asks for Face ID: whose process draws the prompt, is it in any tree, what does it look like after a face that does not match, and what is the passcode screen?")
        let reason = await probeFace()
        await done(terminating: [])
        if let reason { throw XCTSkip(reason) }
    }

    @MainActor
    private func probeFace() async -> String? {
        await ready()
        let app = launchPlayground()
        guard await openCredentials(app, "credentials.biometrics") else { return "the Face ID screen was not reached" }
        let labels = ["Face ID", "Cancel", "Try Face ID Again", "Enter Passcode", "Use Passcode", "Don’t Allow", "Allow", "OK"]
        let status = app.staticTexts["credentials.status"].firstMatch

        tapFirstButton(app, ["credentials.biometrics.face"], "ask for Face ID")
        await awaitSheet(app, labels, 8, "after asking for Face ID")
        let first = await everywhere(app, Self.appBundleId, "face-first", "An app asked for Face ID for the first time: does iOS ask whether the app may use Face ID, or show the prompt itself?")
        if await press(["OK", "Allow"], in: first, app, Self.appBundleId, "let the probe use Face ID") != nil {
            await pause(1)
            await everywhere(app, Self.appBundleId, "face-asking", "The Face ID prompt is up: whose process, what tree, what is left of the app's?")
        }
        note("another face: " + (await SimulatorFace.show(matching: false)))
        await pause(1.5)
        let refused = await everywhere(app, Self.appBundleId, "face-refused", "A face that does not match was shown: what is asked now, with what buttons?")
        await press(["Try Face ID Again"], in: refused, app, Self.appBundleId, "try again")
        note("the enrolled face: " + (await SimulatorFace.show(matching: true)))
        await pause(1.5)
        fact("Face ID only: the app says \"\(labelNow(status))\"")
        if labelNow(status).hasSuffix("asking") { await leave(app, Self.appBundleId, "the Face ID prompt") }

        tapFirstButton(app, ["credentials.biometrics.passcode"], "ask for Face ID or the passcode")
        await awaitSheet(app, labels, 8, "after asking for Face ID or the passcode")
        await everywhere(app, Self.appBundleId, "passcode-first", "An app asked for Face ID or the passcode: what is up?")
        for round in 1...2 {
            note("another face, \(round): " + (await SimulatorFace.show(matching: false)))
            await pause(1.5)
        }
        let passcode = await everywhere(app, Self.appBundleId, "passcode-after-two", "Two faces did not match: is the passcode asked for, in whose tree, with what fields?")
        if await press(["Enter Passcode", "Use Passcode"], in: passcode, app, Self.appBundleId, "go to the passcode") != nil {
            await pause(1.5)
            await everywhere(app, Self.appBundleId, "passcode-field", "The passcode screen: a field, a pad, whose process?")
        }
        await leave(app, Self.appBundleId, "the passcode prompt")
        fact("Face ID or passcode, left: the app says \"\(labelNow(status))\"")
        return nil
    }

    // MARK: - C8: account sheets of an app

    @MainActor
    func testC08_AccountSheets() async throws {
        executionTimeAllowance = 420
        begin("c08-accounts", "An app asks for Sign in with Apple (no Apple Account on the simulator), a saved password and a passkey: what comes up for each, and whose process draws it?")
        let reason = await probeAccounts()
        await done(terminating: [])
        if let reason { throw XCTSkip(reason) }
    }

    @MainActor
    private func probeAccounts() async -> String? {
        await ready()
        let app = launchPlayground()
        guard await openCredentials(app, "credentials.accounts") else { return "the account sheets screen was not reached" }
        let status = app.staticTexts["credentials.status"].firstMatch
        let labels = ["Continue", "Cancel", "Close", "Settings", "Not Now", "Sign In", "OK", "Continue with Passkey"]
        for (id, slug, name) in [("credentials.accounts.apple", "apple", "Sign in with Apple"), ("credentials.accounts.password", "password", "a saved password"), ("credentials.accounts.passkey", "passkey", "a passkey")] {
            tapFirstButton(app, [id], "ask for \(name)")
            await awaitSheet(app, labels, 8, "after asking for \(name)")
            await everywhere(app, Self.appBundleId, "account-\(slug)", "An app asked for \(name): what is up, whose process, what texts and buttons?")
            let said = labelNow(status)
            fact("\(name): the app says \"\(said)\"")
            if said.hasSuffix("asking") {
                await leave(app, Self.appBundleId, name)
                fact("\(name), left: the app says \"\(labelNow(status))\"")
            }
        }
        return nil
    }

    // MARK: - C9: a purchase

    @MainActor
    func testC09_StorePurchase() async throws {
        executionTimeAllowance = 420
        begin("c09-store", "An app starts a purchase with a StoreKit test product, and asks the App Store for earlier purchases: whose process draws the sheets, with what texts and buttons? (Nothing is bought.)")
        let reason = await probeStore()
        await done(terminating: [])
        if let reason { throw XCTSkip(reason) }
    }

    /// The probe's StoreKit test configuration: one consumable for 4.99.
    private static let storeConfiguration = """
    {
      "identifier" : "0A1B2C3D",
      "nonRenewingSubscriptions" : [],
      "products" : [
        {
          "displayPrice" : "4.99", "familyShareable" : false, "internalID" : "1A2B3C4D",
          "localizations" : [ { "description" : "Coins that buy nothing", "displayName" : "Probe coins", "locale" : "en_US" } ],
          "productID" : "dev.jarvis.probe.coins", "referenceName" : "Probe coins", "type" : "Consumable"
        }
      ],
      "settings" : {},
      "subscriptionGroups" : [],
      "version" : { "major" : 3, "minor" : 0 }
    }
    """

    #if canImport(StoreKitTest)
    /// Kept for the length of the probe: the test store goes with its session.
    private var storeSession: SKTestSession?
    #endif

    /// Starts a StoreKit test store for the app. Returns what happened.
    @MainActor
    private func startStore() -> String {
        #if canImport(StoreKitTest)
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("Probe.storekit")
        do {
            try Data(Self.storeConfiguration.utf8).write(to: file, options: .atomic)
            let session = try SKTestSession(contentsOf: file)
            session.resetToDefaultState()
            session.disableDialogs = false
            session.clearTransactions()
            storeSession = session
            return "a StoreKit test session is running"
        } catch {
            return "no StoreKit test session: \(error)"
        }
        #else
        return "StoreKitTest is not in this SDK"
        #endif
    }

    @MainActor
    private func probeStore() async -> String? {
        await ready()
        var session = "not tried"
        tolerant("start the StoreKit test store") { session = startStore() }
        fact("StoreKit test store: \(session)")
        let app = launchPlayground()
        guard await openCredentials(app, "credentials.pay") else { return "the purchase screen was not reached" }
        let status = app.staticTexts["credentials.status"].firstMatch
        let labels = ["Purchase", "Buy", "Cancel", "Confirm", "Sign In", "Use Existing Apple Account", "Use Existing Apple ID", "Close", "OK", "Subscribe"]
        for (id, slug, name) in [("credentials.pay.store", "purchase", "a purchase"), ("credentials.pay.restore", "restore", "the earlier purchases")] {
            tapFirstButton(app, [id], "ask for \(name)")
            await awaitSheet(app, labels, 12, "after asking for \(name)")
            await everywhere(app, Self.appBundleId, "store-\(slug)", "An app asked the App Store for \(name): what is up, whose process, what texts and buttons?")
            fact("\(name): the app says \"\(labelNow(status))\"")
            if labelNow(status).hasSuffix("asking") {
                await leave(app, Self.appBundleId, name)
                fact("\(name), left: the app says \"\(labelNow(status))\"")
            }
        }
        #if canImport(StoreKitTest)
        storeSession = nil
        #endif
        return nil
    }

    // MARK: - C10: Apple Pay

    @MainActor
    func testC10_ApplePay() async throws {
        executionTimeAllowance = 300
        begin("c10-apple-pay", "An app opens Apple Pay with the simulator's test card: whose process draws the sheet, with what texts and buttons, and how does it ask the owner to confirm? (Nothing is paid.)")
        let reason = await probeApplePay()
        await done(terminating: [])
        if let reason { throw XCTSkip(reason) }
    }

    @MainActor
    private func probeApplePay() async -> String? {
        await ready()
        let app = launchPlayground()
        guard await openCredentials(app, "credentials.pay") else { return "the purchase screen was not reached" }
        let status = app.staticTexts["credentials.status"].firstMatch
        tapFirstButton(app, ["credentials.pay.apple"], "open Apple Pay")
        await awaitSheet(app, ["Pay with Passcode", "Pay with Face ID", "Pay", "Cancel", "close", "Close", "Add Card"], 10, "after opening Apple Pay")
        fact("Apple Pay: the app says \"\(labelNow(status))\"")
        await everywhere(app, Self.appBundleId, "apple-pay", "Apple Pay was opened: whose process draws the sheet, what does it say, which button pays?")
        await leave(app, Self.appBundleId, "Apple Pay")
        fact("Apple Pay, left: the app says \"\(labelNow(status))\"")
        return nil
    }
}
