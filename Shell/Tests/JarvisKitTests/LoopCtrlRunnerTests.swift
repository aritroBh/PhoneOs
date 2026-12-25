import Foundation
import JarvisCore
import Synchronization
import Testing
@testable import JarvisKit
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif

/// A LoopCtrl-shaped JSON-RPC server: answers per method from a table.
private final class LoopCtrlStub: Sendable {
    typealias Reply = @Sendable (_ params: JSONValue) -> StubHTTPServer.Response

    let server: StubHTTPServer

    init(_ replies: [String: Reply]) throws {
        server = try StubHTTPServer { request in
            guard let body = try? request.json(), let method = body["method"]?.stringValue else {
                return .text("bad request", status: 400)
            }
            guard let reply = replies[method] else {
                return .json(["jsonrpc": "2.0", "id": body["id"] ?? .null,
                              "error": ["code": -32601, "message": .string("unknown method \(method)")]])
            }
            return reply(body["params"] ?? .null)
        }
    }

    /// The JSON-RPC bodies received, in order.
    func bodies() throws -> [JSONValue] { try server.requests.map { try $0.json() } }

    func methods() throws -> [String] { try bodies().compactMap { $0["method"]?.stringValue } }

    func runner(_ configure: (inout LoopCtrlRunner.Configuration) -> Void = { _ in }, sealer: any RequestSealer = PlaintextSealer()) -> LoopCtrlRunner {
        var configuration = LoopCtrlRunner.Configuration(baseURL: server.baseURL, requestTimeout: 5)
        configure(&configuration)
        return LoopCtrlRunner(configuration: configuration, sealer: sealer)
    }

    deinit { server.stop() }
}

private func ok(_ result: JSONValue) -> StubHTTPServer.Response {
    .json(["jsonrpc": "2.0", "id": 1, "result": result])
}

private func rpcError(_ code: Int, _ message: String) -> StubHTTPServer.Response {
    .json(["jsonrpc": "2.0", "id": 1, "error": ["code": .number(Double(code)), "message": .string(message)]])
}

private let jpegBytes = Data([0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10])
private let treeText = FakePhone.text(for: .settings)

private let standardReplies: [String: LoopCtrlStub.Reply] = [
    "page_source": { _ in ok(["format": "text", "source": .string(treeText), "keyboard": ["visible": false, "covers_from_y": 852]]) },
    "device_info": { _ in ok(["system": ["foreground_app": "com.apple.Preferences"], "orientation": "portrait"]) },
    "screenshot": { _ in ok([
        "format": "jpeg", "encoding": "base64", "data": .string(jpegBytes.base64EncodedString()),
        "pixel_width": 786, "pixel_height": 1704, "point_width": 393, "point_height": 852, "scale": 2,
    ]) },
    "reset": { _ in ok(["message": "reset"]) },
]

private func replies(_ overrides: [String: LoopCtrlStub.Reply]) -> [String: LoopCtrlStub.Reply] {
    standardReplies.merging(overrides) { _, new in new }
}

/// A phone that can be turned, behind a runner that does what LoopCtrl's source does (read, not
/// run): it keeps the screen's size from its first look until `reset`, and `visible_only` leaves
/// out what lies outside that size. `page_source` with `bundle_id` reads that app only.
private final class TurnedPhone: Sendable {
    struct Element: Sendable {
        var line: String
        var x, y: Double
        init(_ line: String, _ x: Double, _ y: Double, _ width: Double, _ height: Double) {
            self.line = "  \(line), {{\(x), \(y)}, {\(width), \(height)}}"
            (self.x, self.y) = (x, y)
        }
    }

    static let portrait = Size(width: 402, height: 874)
    static let landscape = Size(width: 874, height: 402)

    let turned: Mutex<Bool>
    let page: Mutex<[Element]>
    let front = Mutex("com.example.shop")
    /// Runs when the runner has answered `device_info`.
    let afterInfo = Mutex<(@Sendable () -> Void)?>(nil)
    /// Whether the tree's first line says how large the app is.
    let saysSize = Mutex(true)
    private let kept = Mutex<Size?>(nil)

    init(turned: Bool = false, _ page: [Element]) {
        self.turned = Mutex(turned)
        self.page = Mutex(page)
    }

    var size: Size { turned.withLock { $0 } ? Self.landscape : Self.portrait }

    /// The size LoopCtrl would cut with now.
    private func cutSize() -> Size {
        kept.withLock { k in
            let size = k ?? self.size
            k = size
            return size
        }
    }

    func source(of app: String?) -> LoopCtrlStub.Reply {
        { [self] params in
            let front = front.withLock { $0 }
            if let asked = params["bundle_id"]?.stringValue, asked != front {
                return rpcError(-32000, "\(asked) is not in front")
            }
            let cut = cutSize()
            let elements = page.withLock { $0 }.filter { $0.x < cut.width && $0.y < cut.height }.map(\.line)
            let first = saysSize.withLock { $0 } ? "Application, label: 'Shop', {{0, 0}, {\(size.width), \(size.height)}}" : "Other, {{0, 0}, {0, 0}}"
            return ok(["format": "text", "source": .string(([first] + elements).joined(separator: "\n")), "keyboard": ["visible": false]])
        }
    }

    func replies(tap: @escaping @Sendable () -> Void = {}) -> [String: LoopCtrlStub.Reply] {
        [
            "device_info": { [self] _ in
                defer { afterInfo.withLock { $0 }?() }
                return ok(["system": ["foreground_app": .string(front.withLock { $0 }), "screen_locked": false],
                           "orientation": .string(turned.withLock { $0 } ? "landscape_left" : "portrait")])
            },
            "page_source": source(of: nil),
            "reset": { [self] _ in
                kept.withLock { $0 = nil }
                return ok(["message": "reset"])
            },
            "screenshot": { [self] _ in ok([
                "format": "jpeg", "data": .string(jpegBytes.base64EncodedString()), "scale": 3,
                "pixel_width": .number(size.width * 3), "pixel_height": .number(size.height * 3),
                "point_width": .number(size.width), "point_height": .number(size.height),
            ]) },
            "tap": { _ in
                tap()
                return ok(["message": "tapped"])
            },
        ]
    }

    static let cart = [Element("Button, label: 'Checkout'", 100, 700, 200, 50)]
    static let checkout = [
        Element("StaticText, label: 'Checkout'", 390, 12, 94, 20), Element("Button, label: 'Place order'", 60, 180, 220, 50),
        Element("StaticText, label: 'Total $512.40'", 600, 190, 180, 30),
    ]
}

/// One command and the request it must become.
struct CommandCase: Sendable, CustomTestStringConvertible {
    var command: RunnerCommand
    var method: String
    var params: JSONValue
    var testDescription: String { "\(command) -> \(method)" }
}

@Suite("LoopCtrlRunner against a stub JSON-RPC server", .timeLimit(.minutes(1)))
struct LoopCtrlRunnerTests {
    /// Before: the size came from a screenshot at the first look and stayed for the run, so a
    /// phone that was turned had half its screen cut off (review TAP-5). It is the size of the
    /// app in the tree's first line now, and no screenshot is needed for it.
    @Test("snapshot: device_info + page_source of that app, the screen's size from the tree")
    func snapshotShape() async throws {
        let stub = try LoopCtrlStub(standardReplies)
        let runner = stub.runner { $0.appNames = [settingsBundle: "Settings"] }

        let first = try await runner.snapshot(includeScreenshot: false)
        #expect(first.source == treeText)
        #expect(first.appBundleId == settingsBundle)
        #expect(first.appName == "Settings")
        #expect(first.screenSize == Size(width: 393, height: 852))
        #expect(first.keyboardVisible == false)
        #expect(first.orientation == .portrait)
        #expect(first.screenshot == nil)
        #expect(first.notes.isEmpty)
        // `reset`: a runner that has served for days may keep a size from before the phone was turned.
        #expect(try stub.methods() == ["device_info", "reset", "page_source"])

        let second = try await runner.snapshot(includeScreenshot: false)
        #expect(second.notes.isEmpty)
        #expect(try stub.methods() == ["device_info", "reset", "page_source", "device_info", "page_source"])

        let request = try #require(stub.server.requests.dropFirst(2).first, "the page_source request")
        #expect(request.method == "POST")
        #expect(request.path == "/rpc")
        #expect(request.headers["content-type"] == "application/json")
        let body = try request.json()
        #expect(body["jsonrpc"] == "2.0")
        #expect(body["id"]?.numberValue != nil)
        // The app by its id: read by "whatever is in front" the tree could be another app's (TAP-9).
        #expect(body["params"] == ["visible_only": true, "max_children": 50, "bundle_id": .string(settingsBundle)])
        let ids = try stub.bodies().compactMap { $0["id"]?.numberValue }
        #expect(Set(ids).count == ids.count, "request ids are unique")
    }

    @Test("snapshot with a screenshot decodes the image and its sizes")
    func snapshotWithScreenshot() async throws {
        let stub = try LoopCtrlStub(standardReplies)
        let observation = try await stub.runner().snapshot(includeScreenshot: true)
        let shot = try #require(observation.screenshot)
        #expect(shot.data == jpegBytes)
        #expect(shot.mimeType == "image/jpeg")
        #expect(shot.pixelWidth == 786 && shot.pixelHeight == 1704)
        #expect(shot.scale == 2)
        #expect(observation.screenSize == Size(width: 393, height: 852))
        #expect(try stub.methods() == ["device_info", "reset", "page_source", "screenshot"])
    }

    /// Before: a configured size was used whatever the tree said, which is wrong on a turned
    /// phone. It stands in for the tree now, not over it.
    @Test("a configured screen size is used, without a screenshot, when the tree does not say one")
    func configuredSize() async throws {
        let tree = "Window, {{0, 0}, {440, 956}}\n  Button, label: 'OK', {{10, 10}, {60, 40}}"
        let stub = try LoopCtrlStub(replies(["page_source": { _ in ok(["format": "text", "source": .string(tree), "keyboard": ["visible": false]]) }]))
        let observation = try await stub.runner { $0.screenSize = Size(width: 440, height: 956) }.snapshot(includeScreenshot: false)
        #expect(observation.screenSize == Size(width: 440, height: 956))
        #expect(try stub.methods() == ["device_info", "reset", "page_source"])

        let said = try LoopCtrlStub(standardReplies)
        #expect(try await said.runner { $0.screenSize = Size(width: 440, height: 956) }.snapshot(includeScreenshot: false).screenSize
            == Size(width: 393, height: 852))
    }

    @Test("a phone that is turned: the size and the whole tree follow, there and back")
    func turned() async throws {
        let phone = TurnedPhone(TurnedPhone.checkout)
        let stub = try LoopCtrlStub(phone.replies())
        let runner = stub.runner()
        let upright = try await runner.snapshot(includeScreenshot: false)
        #expect(upright.screenSize == TurnedPhone.portrait)
        #expect(!upright.source!.contains("$512.40"), "at x = 600 it is not on an upright screen")

        phone.turned.withLock { $0 = true }
        for _ in 1...2 {
            let sideways = try await runner.snapshot(includeScreenshot: false)
            #expect(sideways.screenSize == TurnedPhone.landscape)
            #expect(sideways.source!.contains("$512.40"), "the right half was cut off: \(sideways.source!)")
        }
        // Read twice only in the look that found it turned.
        #expect(try stub.methods().filter { $0 == "page_source" }.count == 4)

        phone.turned.withLock { $0 = false }
        #expect(try await runner.snapshot(includeScreenshot: false).screenSize == TurnedPhone.portrait)
    }

    @Test("a runner that kept the size from before this run is told to forget it at the first look")
    func staleSizeFromBefore() async throws {
        let phone = TurnedPhone(TurnedPhone.checkout)
        let stub = try LoopCtrlStub(phone.replies())
        _ = try await stub.runner().snapshot(includeScreenshot: false) // another run, upright
        phone.turned.withLock { $0 = true }
        let observation = try await stub.runner().snapshot(includeScreenshot: false)
        #expect(observation.source!.contains("$512.40"))
    }

    @Test("a picture for the Live view between two looks does not hide that the phone was turned")
    func turnedUnderTheLiveView() async throws {
        let phone = TurnedPhone(TurnedPhone.checkout)
        let stub = try LoopCtrlStub(phone.replies())
        let runner = stub.runner()
        _ = try await runner.snapshot(includeScreenshot: false)
        phone.turned.withLock { $0 = true }
        _ = try await runner.viewerScreenshot()
        #expect(try await runner.snapshot(includeScreenshot: false).source!.contains("$512.40"))
    }

    @Test("a tree that does not say its size: a screenshot says it, at every look")
    func sizeFromScreenshot() async throws {
        let phone = TurnedPhone(TurnedPhone.checkout)
        phone.saysSize.withLock { $0 = false }
        let stub = try LoopCtrlStub(phone.replies())
        let runner = stub.runner()
        let upright = try await runner.snapshot(includeScreenshot: false)
        #expect(upright.screenSize == TurnedPhone.portrait)
        #expect(upright.screenshot == nil, "nobody asked for a picture")
        #expect(upright.notes.contains { $0.contains("taken from a screenshot") })
        phone.turned.withLock { $0 = true }
        let sideways = try await runner.snapshot(includeScreenshot: false)
        #expect(sideways.screenSize == TurnedPhone.landscape && sideways.source!.contains("$512.40"))
    }

    @Test("a runner that cannot forget its size gives no look: half a screen is never taken for a whole one")
    func cannotForget() async throws {
        var answers = TurnedPhone(TurnedPhone.checkout).replies()
        answers["reset"] = nil
        let stub = try LoopCtrlStub(answers)
        let runner = stub.runner()
        await #expect(throws: LoopCtrlError.rpcError(method: "reset", code: -32601, message: "unknown method reset")) {
            _ = try await runner.snapshot(includeScreenshot: false)
        }
    }

    @Test("an app that comes to the front in the middle of a look is not read under the name of the one before")
    func appChangesInALook() async throws {
        let phone = TurnedPhone(TurnedPhone.cart)
        let stub = try LoopCtrlStub(phone.replies())
        let runner = stub.runner()
        phone.afterInfo.withLock { $0 = { phone.front.withLock { $0 = "com.example.bank" } } }
        await #expect(throws: LoopCtrlError.rpcError(method: "page_source", code: -32000, message: "com.example.shop is not in front")) {
            _ = try await runner.snapshot(includeScreenshot: false)
        }
        #expect(try await runner.snapshot(includeScreenshot: false).appBundleId == "com.example.bank")
    }

    @Test("an order on a turned phone is asked with its amount")
    func turnedCheckout() async throws {
        let phone = TurnedPhone(TurnedPhone.cart)
        let stub = try LoopCtrlStub(phone.replies(tap: {
            // The checkout opens, and the owner turns the phone to read it. Then the order is made.
            let ordered = phone.turned.withLock { t in
                defer { t = true }
                return t
            }
            phone.page.withLock { $0 = ordered ? [] : TurnedPhone.checkout }
        }))
        let model = FakeModel { request, _ in
            if let order = elementIndex(request, role: "Button", label: "Place order") { return tapJSON(order) }
            if let checkout = elementIndex(request, role: "Button", label: "Checkout") { return tapJSON(checkout) }
            return #"{"thought":"nothing to tap","action":"fail","reason":"no button"}"#
        }
        let gate = FakeGate()
        let config = try SessionConfigBuilder.make(capabilities: model.capabilities, knownApps: [AppInfo(bundleId: "com.example.shop", name: "Shop")],
                                                   adjustPolicy: { $0.firstUseApproval = false })
        let driver = try SessionDriver(
            config: config, task: TaskSpec(id: "t", text: "Order what is in my cart"), memoryJSON: "",
            dependencies: DriverDependencies(runner: stub.runner(), model: model, tools: ToolRegistry(), human: gate, memory: RecordingMemory(),
                                             screenshots: ScreenshotStore()),
            configuration: DriverConfiguration(observeRetryDelay: .milliseconds(10), lockWatchInterval: nil)
        )
        _ = await driver.run()
        let order = try #require(gate.confirms.last { $0.summary.contains("Place order") }, "\(gate.confirms.map(\.summary))")
        #expect(order.summary.contains("$512.40"), "\(order.summary)")
        #expect(order.category == .payment)
    }

    @Test("lenient decoding: object foreground_app, missing keyboard and orientation become notes")
    func lenientDecoding() async throws {
        let tree = treeText + "\n  Keyboard, {{0, 500}, {393, 352}}"
        let stub = try LoopCtrlStub(replies([
            "page_source": { _ in ok(["source": .string(tree)]) },
            "device_info": { _ in ok(["system": ["foreground_app": ["bundle_id": "com.apple.mobilesafari", "name": "Safari"]]]) },
        ]))
        let observation = try await stub.runner { $0.screenSize = screenSize }.snapshot(includeScreenshot: false)
        #expect(observation.appBundleId == "com.apple.mobilesafari")
        #expect(observation.appName == "Safari")
        #expect(observation.keyboardVisible, "sniffed from the Keyboard line")
        #expect(observation.orientation == .portrait)
        #expect(observation.notes.count == 3)
        #expect(observation.notes.contains { $0.contains("no 'format'") })
        #expect(observation.notes.contains { $0.contains("judged from the tree") })
        #expect(observation.notes.contains { $0.contains("assuming portrait") })
    }

    @Test("screen_locked: a locked snapshot skips page_source; lockState reads it; a locked refusal is typed")
    func lockedRunner() async throws {
        let locked = Mutex(true)
        let stub = try LoopCtrlStub(replies(["device_info": { _ in
            ok(["system": ["foreground_app": "com.apple.springboard", "screen_locked": .bool(locked.withLock { $0 })], "orientation": "portrait"])
        }, "tap": { _ in rpcError(-32000, "Device is locked") }]))
        let runner = stub.runner { $0.screenSize = Size(width: 393, height: 852) }
        let observation = try await runner.snapshot(includeScreenshot: false)
        #expect(observation.deviceLocked)
        #expect(observation.appBundleId == "com.apple.springboard")
        #expect(try stub.methods() == ["device_info"], "no page_source while locked")
        #expect(try await runner.lockState() == .locked)
        let refused = try await runner.perform(.tap(x: 1, y: 2))
        #expect(refused.failure == .deviceLocked)
        #expect(!refused.ok)
        locked.withLock { $0 = false }
        #expect(try await runner.lockState() == .unlocked)
        #expect(try await runner.snapshot(includeScreenshot: false).deviceLocked == false)
    }

    @Test("a refusal that only mentions a lock is a failed step while the phone is unlocked")
    func refusalThatMentionsALock() async throws {
        // Both texts are LoopCtrl's own; "blocked" contains "locked". Read as a lock they cost
        // no step and no failure, and the same command was sent until the time limit.
        let texts = ["Could not leave 'Shop': a modal alert can hold focus, or the device may be locked (call is_locked).",
                     "The swipe starts on an anti-bot check; report the step as blocked by verification."]
        for text in texts {
            let stub = try LoopCtrlStub(replies(["device_info": { _ in
                ok(["system": ["foreground_app": "com.example.shop", "screen_locked": false], "orientation": "portrait"])
            }, "home": { _ in rpcError(-32000, text) }]))
            let result = try await stub.runner().perform(.pressKey(key: .home))
            #expect(!result.ok && result.failure == nil, "\(result)")
            #expect(result.error?.contains(text.prefix(20)) == true)
        }
        // A runner that cannot say whether the phone is locked is believed, as before.
        let silent = try LoopCtrlStub(replies(["home": { _ in rpcError(-32000, "Device is locked") }]))
        #expect(try await silent.runner().perform(.pressKey(key: .home)).failure == .deviceLocked)
    }

    @Test("no screen_locked key: the lock state is unknown and snapshots are unlocked")
    func lockUnknown() async throws {
        let stub = try LoopCtrlStub(standardReplies)
        let runner = stub.runner { $0.screenSize = Size(width: 393, height: 852) }
        #expect(try await runner.lockState() == .unknown)
        #expect(try await runner.snapshot(includeScreenshot: false).deviceLocked == false)
    }

    @Test("landscape orientation strings are mapped")
    func orientation() async throws {
        let stub = try LoopCtrlStub(replies([
            "device_info": { _ in ok(["system": ["foreground_app": "com.example"], "orientation": "landscapeLeft"]) },
        ]))
        let observation = try await stub.runner { $0.screenSize = screenSize }.snapshot(includeScreenshot: false)
        #expect(observation.orientation == .landscapeLeft)
        #expect(observation.notes.isEmpty)
    }

    @Test("unknown shapes are typed errors, not guesses")
    func typedShapeErrors() async throws {
        let cases: [([String: LoopCtrlStub.Reply], LoopCtrlError)] = [
            (["page_source": { _ in ok(["format": "text"]) }],
             .missingField(method: "page_source", field: "source")),
            (["page_source": { _ in ok(["format": "json", "source": "{}"]) }],
             .unexpectedValue(method: "page_source", field: "format", found: "\"json\"")),
            (["page_source": { _ in ok(["format": "text", "source": 3]) }],
             .unexpectedValue(method: "page_source", field: "source", found: "number")),
            (["device_info": { _ in ok(["system": [:]]) }],
             .missingField(method: "device_info", field: "system.foreground_app")),
            (["device_info": { _ in ok(["system": ["foreground_app": 7]]) }],
             .unexpectedValue(method: "device_info", field: "system.foreground_app", found: "7")),
            (["screenshot": { _ in ok(["data": "!!!not base64!!!", "pixel_width": 1, "pixel_height": 1]) }],
             .unexpectedValue(method: "screenshot", field: "data", found: "not base64 (string)")),
            (["screenshot": { _ in ok(["data": .string(jpegBytes.base64EncodedString())]) }],
             .missingField(method: "screenshot", field: "pixel_width")),
        ]
        for (overrides, expected) in cases {
            let stub = try LoopCtrlStub(replies(overrides))
            await #expect(throws: expected) {
                _ = try await stub.runner().snapshot(includeScreenshot: true)
            }
        }
    }

    static let commandCases: [CommandCase] = [
        CommandCase(command: .tap(x: 196.5, y: 222), method: "tap", params: ["x": 196.5, "y": 222]),
        CommandCase(command: .longPress(x: 10, y: 20, durationMs: 800), method: "long_press", params: ["x": 10, "y": 20, "duration": 0.8]),
        CommandCase(command: .swipe(from: Point(x: 200, y: 700), to: Point(x: 200, y: 200), durationMs: 300), method: "drag",
                    params: ["from_x": 200, "from_y": 700, "to_x": 200, "to_y": 200, "duration": 0.3]),
        CommandCase(command: .typeText(text: "hello, 'world'"), method: "type", params: ["text": "hello, 'world'"]),
        CommandCase(command: .pressKey(key: .return), method: "type", params: ["text": "", "submit": true]),
        CommandCase(command: .pressKey(key: .delete), method: "type", params: ["text": "\u{8}"]),
        CommandCase(command: .pressKey(key: .tab), method: "type", params: ["text": "\t"]),
        CommandCase(command: .pressKey(key: .space), method: "type", params: ["text": " "]),
        CommandCase(command: .pressKey(key: .escape), method: "type", params: ["text": "\u{1B}"]),
        CommandCase(command: .pressKey(key: .home), method: "home", params: [:]),
        CommandCase(command: .launchApp(bundleId: "com.apple.mobilesafari"), method: "launch_app", params: ["bundle_id": "com.apple.mobilesafari"]),
        CommandCase(command: .openUrl(url: "https://example.com/a?b=c"), method: "open_url", params: ["url": "https://example.com/a?b=c"]),
        CommandCase(command: .wait(ms: 1_500), method: "wait", params: ["duration": 1.5]),
    ]

    @Test("each RunnerCommand maps to its JSON-RPC request", arguments: commandCases)
    func commandMapping(_ c: CommandCase) async throws {
        let stub = try LoopCtrlStub([c.method: { _ in ok(["message": "done"]) }])
        let result = try await stub.runner().perform(c.command)
        #expect(result == RunnerResult(ok: true, error: nil))
        let body = try #require(try stub.bodies().first)
        #expect(body["method"] == .string(c.method))
        #expect(body["params"] == c.params)
    }

    @Test("a key of the keyboard is not touched: this runner cannot see whether it is still there")
    func noKeys() async throws {
        let stub = try LoopCtrlStub(["tap": { _ in ok([:]) }])
        let result = try await stub.runner().perform(.touchKey(key: "e", x: 113, y: 690))
        #expect(!result.ok && result.failure == nil)
        #expect(try stub.methods().isEmpty)
    }

    @Test("activate_app launch strategy")
    func activateStrategy() async throws {
        let stub = try LoopCtrlStub(["activate_app": { _ in ok([:]) }])
        let result = try await stub.runner { $0.launchStrategy = .activateApp }.perform(.launchApp(bundleId: "com.example"))
        #expect(result.ok)
        #expect(try stub.methods() == ["activate_app"])
    }

    @Test("a business error is a failed RunnerResult")
    func businessError() async throws {
        let stub = try LoopCtrlStub(["tap": { _ in rpcError(-32000, "element not hittable") }])
        let result = try await stub.runner().perform(.tap(x: 1, y: 2))
        #expect(result == RunnerResult(ok: false, error: "element not hittable (tap error -32000)"))
    }

    @Test("an unknown method is a failed RunnerResult")
    func unknownMethod() async throws {
        let stub = try LoopCtrlStub([:])
        let result = try await stub.runner().perform(.pressKey(key: .home))
        #expect(!result.ok)
        #expect(result.error?.contains("-32601") == true)
    }

    @Test("an auth error asks for pairing")
    func authError() async throws {
        let stub = try LoopCtrlStub(["tap": { _ in rpcError(-32099, "bad envelope") }])
        // The runner did not even look at the command: it certainly did not happen.
        await #expect {
            _ = try await stub.runner().perform(.tap(x: 1, y: 2))
        } throws: { error in
            (error as? CommandNotSent)?.underlying as? LoopCtrlError == .authenticationRequired("bad envelope")
        }
    }

    @Test("a runner that gave up waiting for its own typing: nobody knows what was typed")
    func runnerTimeout() async throws {
        let stub = try LoopCtrlStub(["type": { _ in rpcError(-32000, "Request timed out after 6s") }])
        let result = try await stub.runner().perform(.typeText(text: "a long text"))
        #expect(!result.ok)
        #expect(result.failure == .unanswered)
    }

    @Test("snapshot calls turn runner errors into rpcError")
    func snapshotRPCError() async throws {
        let stub = try LoopCtrlStub(replies(["page_source": { _ in rpcError(-32603, "snapshot failed") }]))
        await #expect(throws: LoopCtrlError.rpcError(method: "page_source", code: -32603, message: "snapshot failed")) {
            _ = try await stub.runner().snapshot(includeScreenshot: false)
        }
    }

    @Test("HTTP and body errors are typed")
    func httpErrors() async throws {
        let s500 = try LoopCtrlStub(["tap": { _ in .text("boom", status: 500) }])
        await #expect(throws: LoopCtrlError.httpStatus(500, body: "boom")) {
            _ = try await s500.runner().perform(.tap(x: 1, y: 2))
        }
        let garbage = try LoopCtrlStub(["tap": { _ in .text("<html>", status: 200) }])
        await #expect(throws: LoopCtrlError.malformedResponse(method: "tap", reason: "not a JSON object: <html>")) {
            _ = try await garbage.runner().perform(.tap(x: 1, y: 2))
        }
    }

    @Test("an unreachable runner is a transport error")
    func unreachable() async throws {
        // A port held bound but never listening: refused at once, and no server of a
        // parallel test can take it over (a stopped stub's port could be reused).
        let refusing = try RefusingPort()
        let runner = LoopCtrlRunner(configuration: LoopCtrlRunner.Configuration(baseURL: refusing.baseURL, requestTimeout: 5),
                                    sealer: PlaintextSealer())
        await #expect {
            _ = try await runner.perform(.tap(x: 1, y: 2))
        } throws: { error in
            if case LoopCtrlError.transport = error { return true }
            return false
        }
        withExtendedLifetime(refusing) {}
    }

    @Test("a runner that does not answer times out")
    func timeout() async throws {
        // No reply until the test is over: only the timeout can end the request.
        let held = DispatchSemaphore(value: 0)
        defer { held.signal() }
        let stub = try LoopCtrlStub(["tap": { _ in
            held.wait()
            return .json(["jsonrpc": "2.0", "id": 1, "result": [:]])
        }])
        let runner = stub.runner { $0.requestTimeout = 0.3 }
        await #expect {
            _ = try await runner.perform(.tap(x: 1, y: 2))
        } throws: { error in
            if case LoopCtrlError.transport = error { return true }
            return false
        }
    }

    @Test("the sealer wraps requests and unwraps responses")
    func sealer() async throws {
        struct Base64Sealer: RequestSealer {
            func seal(body: Data, into request: URLRequest) async throws -> URLRequest {
                var request = request
                request.setValue("test-1", forHTTPHeaderField: "X-Seal")
                request.httpBody = try JSONValue.object(["ct": .string(body.base64EncodedString())]).encoded()
                return request
            }

            func unseal(body: Data, response: HTTPURLResponse) async throws -> Data {
                guard let ct = try JSONValue(parsing: body)["ct"]?.stringValue, let plain = Data(base64Encoded: ct) else {
                    throw InjectedError(message: "not sealed")
                }
                return plain
            }
        }
        let server = try StubHTTPServer { request in
            guard request.headers["x-seal"] == "test-1",
                  let ct = try? request.json()["ct"]?.stringValue,
                  let inner = Data(base64Encoded: ct),
                  let method = try? JSONValue(parsing: inner)["method"]?.stringValue, method == "home"
            else { return .text("unsealed request", status: 400) }
            let reply = (try? JSONValue.object(["jsonrpc": "2.0", "id": 1, "result": ["message": "ok"]]).encoded()) ?? Data()
            return .json(["ct": .string(reply.base64EncodedString())])
        }
        defer { server.stop() }
        let runner = LoopCtrlRunner(configuration: .init(baseURL: server.baseURL, requestTimeout: 5), sealer: Base64Sealer())
        #expect(try await runner.perform(.pressKey(key: .home)).ok)
    }

    @Test("LoopCtrlRunner drives the real core end to end")
    func endToEndWithDriver() async throws {
        // A stateful stub: the Settings app of FakePhone, served over JSON-RPC.
        let phone = FakePhone()
        let stub = try LoopCtrlStub(replies([
            "page_source": { _ in ok(["format": "text", "source": .string(FakePhone.text(for: phone.page)), "keyboard": ["visible": false]]) },
            "tap": { params in
                let x = params["x"]?.numberValue ?? -1
                let y = params["y"]?.numberValue ?? -1
                phone.apply(.tap(x: x, y: y))
                return ok(["message": "tapped"])
            },
        ]))
        let h = Harness()
        let config = try SessionConfigBuilder.make(capabilities: h.model.capabilities, knownApps: [AppInfo(bundleId: settingsBundle, name: "Settings")])
        let deps = DriverDependencies(runner: stub.runner(), model: h.model, tools: h.tools, human: h.gate, memory: h.memory, screenshots: h.screenshots)
        let driver = try SessionDriver(config: config, task: h.task, memoryJSON: "", dependencies: deps)
        let result = await driver.run()
        #expect(result.outcome.status == .success)
        #expect(phone.page == .wifiOff)
        #expect(try stub.methods().filter { $0 == "tap" }.count == 2)
        // The text tree is unverified: the owner was asked before both taps, with the warning.
        #expect(h.gate.confirms.filter { $0.category != .firstUse }.map(\.category) == [.unverified, .systemSetting])
        #expect(allWarned(h.gate.confirms))
    }
}
