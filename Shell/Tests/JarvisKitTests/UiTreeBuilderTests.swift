import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

private typealias T = XCUIElementTypeCode

private func raw(_ type: UInt, _ label: String = "", value: String? = nil, id: String = "", placeholder: String? = nil,
                 _ frame: Rect, enabled: Bool = true, selected: Bool = false, focus: Bool? = nil,
                 _ children: [RawElement] = []) -> RawElement {
    RawElement(elementType: type, label: label, value: value, identifier: id, placeholder: placeholder,
               frame: frame, isEnabled: enabled, isSelected: selected, hasFocus: focus, children: children)
}

private func raw(_ type: UInt, _ frame: Rect, _ children: [RawElement] = []) -> RawElement {
    RawElement(elementType: type, frame: frame, children: children)
}

private let full = Rect(x: 0, y: 0, width: 393, height: 852)

/// A login screen as an XCUITest snapshot of the playground would copy it.
private let loginSnapshot = raw(T.application, "Jarvis", full, [
    raw(T.window, full, [
        raw(T.navigationBar, "Login form", id: "Login form", Rect(x: 0, y: 59, width: 393, height: 96), [
            raw(T.button, "Playground", Rect(x: 8, y: 62, width: 100, height: 44)),
            raw(T.staticText, "Login form", Rect(x: 140, y: 70, width: 113, height: 22)),
        ]),
        raw(T.textField, "Username", value: "Username", id: "login.username", placeholder: "Username",
            Rect(x: 16, y: 180, width: 361, height: 44)),
        raw(T.secureTextField, "Password", value: "••••••••", id: "login.password", placeholder: "Password",
            Rect(x: 16, y: 240, width: 361, height: 44), focus: true),
        raw(T.button, "Sign In", id: "login.submit", Rect(x: 16, y: 300, width: 361, height: 50), enabled: false),
        raw(T.switch, "Show tips", value: "1", Rect(x: 312, y: 380, width: 51, height: 31)),
        raw(T.staticText, "Off screen", Rect(x: 16, y: 1_200, width: 200, height: 20)),
        raw(T.other, Rect(x: 0, y: 0, width: 0, height: 0)),
        raw(T.keyboard, Rect(x: 0, y: 560, width: 393, height: 292), [
            raw(T.key, "q", Rect(x: 3, y: 570, width: 36, height: 42)),
        ]),
        raw(999, "Mystery", Rect(x: 16, y: 420, width: 100, height: 20)),
    ]),
])

@Suite("UiTreeBuilder: XCUITest snapshot copies to the core's UiNode", .timeLimit(.minutes(1)))
struct UiTreeBuilderTests {
    /// Signing in: the core sees a password being typed and that the typing stopped, never how
    /// long it is, let alone the text.
    @Test("a filled secure field has a mark that changes with its length and tells nothing else")
    func filledMark() throws {
        func filled(_ value: String?, placeholder: String? = "Password") throws -> UInt32? {
            let field = raw(T.secureTextField, "Password", value: value, placeholder: placeholder, Rect(x: 16, y: 240, width: 361, height: 44))
            let built = UiTreeBuilder.build(raw(T.application, full, [field]), screenSize: Size(width: 393, height: 852))
            let node = try #require(built.root.children.first)
            #expect(node.value == nil && node.secure)
            return node.filled
        }
        #expect(try filled(nil) == nil)
        #expect(try filled("") == nil)
        #expect(try filled("Password") == nil, "the placeholder of an empty field")
        let marks = try (1...40).map { try #require(try filled(String(repeating: "•", count: $0))) }
        #expect(Set(marks).count == marks.count, "two lengths, two marks")
        #expect(try filled("••••") == marks[3], "the same length, the same mark")
        // Not the length itself, nor anything that grows with it.
        #expect(marks != marks.sorted() && !zip(marks, 1...).contains { $0 == UInt32($1) })
    }

    @Test("roles, values, flags and visibility")
    func conversion() throws {
        let result = UiTreeBuilder.build(loginSnapshot, screenSize: Size(width: 393, height: 852))
        #expect(result.nodeCount == loginSnapshot.count)
        #expect(result.keyboardVisible)
        #expect(result.unmappedTypes == ["Other": 1, "Type999": 1])

        let window = try #require(result.root.children.first)
        #expect(result.root.role == .application)
        #expect(result.root.label == "Jarvis")
        let nodes = window.children
        #expect(nodes[0].role == .navigationBar)
        #expect(nodes[0].identifier == "Login form")

        let username = nodes[1]
        #expect(username.role == .textField)
        #expect(username.value == nil, "XCUITest reports the placeholder as the value of an empty field")
        #expect(username.placeholder == "Username")

        let password = nodes[2]
        #expect(password.role == .secureTextField)
        #expect(password.secure)
        #expect(password.value == nil, "secure values never leave the runner")
        #expect(password.filled == UiTreeBuilder.filledMark(length: 8), "that it holds something does")
        #expect(username.filled == nil)
        #expect(password.focused)

        let signIn = nodes[3]
        #expect(signIn.role == .button)
        #expect(!signIn.enabled)
        #expect(signIn.identifier == "login.submit")

        #expect(nodes[4].role == .switch)
        #expect(nodes[4].value == "1")
        #expect(!nodes[5].visible, "below the screen")
        #expect(!nodes[6].visible, "zero area")
        #expect(nodes[7].role == .keyboard)
        #expect(nodes[8].role == .other(name: "Type999"))
        #expect(nodes.allSatisfy { $0.hittable == $0.visible })
    }

    @Test("every XCTest type maps; icons and menu items are pressable; containers stay containers")
    func roleTable() {
        #expect(T.role(T.icon) == .button)
        // Probe run 134: a menu item keeps its own role (the core recognises the edit menu by
        // it); a popover is still a sheet (the share sheet is a raw `Popover`).
        #expect(T.role(T.menuItem) == .other(name: "MenuItem"))
        #expect(T.role(T.popover) == .sheet)
        #expect(T.role(T.sheet) == .sheet)
        #expect(T.role(T.toggle) == .switch)
        #expect(T.role(T.cell) == .cell)
        #expect(T.role(T.webView) == .webView)
        #expect(T.role(T.alert) == .alert)
        #expect(T.role(T.segmentedControl) == .other(name: "SegmentedControl"))
        #expect(T.role(T.pickerWheel) == .picker)
        #expect(T.role(T.searchField) == .searchField)
        for raw in UInt(0)...82 {
            #expect(!T.name(raw).hasPrefix("Type"), "type \(raw) has a name")
        }
    }

    @Test("probe run 134: a raw MenuItem keeps its role through the typed tree")
    func menuItemThroughTheTree() throws {
        let menu = raw(T.application, "Jarvis", full, [
            raw(T.window, full, [
                raw(T.collectionView, Rect(x: 20, y: 220, width: 312, height: 44), [
                    raw(T.menuItem, "Replace…", Rect(x: 148, y: 220, width: 99, height: 44), [
                        raw(T.staticText, "Replace…", Rect(x: 164, y: 233, width: 67, height: 18)),
                    ]),
                ]),
            ]),
        ])
        let result = UiTreeBuilder.build(menu, screenSize: Size(width: 393, height: 852))
        let item = try #require(result.root.children.first?.children.first?.children.first)
        #expect(item.role == .other(name: "MenuItem"))
        #expect(item.label == "Replace…")
        #expect(UiTreeBuilder.roleName(item.role) == "Other(MenuItem)")
        #expect(result.unmappedTypes["MenuItem"] == 1)
    }

    @Test("label falls back to title, empty strings become nil, unknown screen keeps every frame visible")
    func fallbacks() {
        let element = RawElement(elementType: T.button, title: "Done", frame: Rect(x: 0, y: 2_000, width: 10, height: 10))
        let result = UiTreeBuilder.build(element, screenSize: nil)
        #expect(result.root.label == "Done")
        #expect(result.root.identifier == nil)
        #expect(result.root.visible)
        #expect(!result.keyboardVisible)
    }

    @Test("non-finite, huge and negative frames never trap: sanitised for the core, printed in dumps")
    func hostileFrames() async throws {
        let frames: [Rect] = [
            Rect(x: .nan, y: 0, width: 10, height: 10),
            Rect(x: 0, y: .infinity, width: 10, height: 10),
            Rect(x: -.infinity, y: 0, width: .infinity, height: .infinity),
            Rect(x: 1e300, y: -1e300, width: 1e300, height: 10),
            Rect(x: -5, y: -5, width: -20, height: -30),
            Rect(x: 0, y: 0, width: 0, height: 0),
            Rect(x: -0.0, y: .nan, width: .nan, height: .greatestFiniteMagnitude),
        ]
        let hostile = RawElement(elementType: T.application, label: "SpringBoard",
                                 frame: Rect(x: 0, y: 0, width: 440, height: 956),
                                 children: frames.map { RawElement(elementType: T.button, label: "b", frame: $0) })
        for size in [Size(width: 440, height: 956), Size(width: .nan, height: .infinity)] {
            let result = UiTreeBuilder.build(hostile, screenSize: size)
            #expect(result.sanitizedFrames == 6)
            for child in result.root.children {
                #expect(child.frame.isFinite)
                #expect(child.frame.width >= 0 && child.frame.height >= 0)
                #expect(abs(child.frame.x) <= Rect.coordinateLimit && abs(child.frame.y) <= Rect.coordinateLimit)
            }
            #expect(!UiTreeBuilder.dump(result.root).isEmpty)
        }
        let rawDump = UiTreeBuilder.dump(hostile)
        #expect(rawDump.contains("{{nan, 0}, {10, 10}}"))
        #expect(rawDump.contains("{{-inf, 0}, {inf, inf}}"))
        #expect(rawDump.contains("{{1e+300, -1e+300}, {1e+300, 10}}"))
        #expect(rawDump.contains("{{-5, -5}, {-20, -30}}"))

        // The sanitised tree goes through the core without trouble.
        let built = UiTreeBuilder.build(hostile, screenSize: Size(width: 440, height: 956))
        let model = FakeModel { _, _ in #"{"thought":"seen","action":"done","summary":"ok"}"# }
        let h = Harness()
        let driver = try SessionDriver(
            config: try SessionConfigBuilder.make(capabilities: model.capabilities),
            task: TaskSpec(id: "hostile", text: "Look"), memoryJSON: "",
            dependencies: DriverDependencies(runner: StaticTreePhone(root: built.root), model: model, tools: h.tools,
                                             human: h.gate, memory: h.memory, screenshots: h.screenshots)
        )
        #expect(await driver.run().outcome.status == .success)
    }

    @Test("total numeric conversions")
    func safeNumbers() {
        #expect(Double.nan.clampedInt == 0)
        #expect(Double.infinity.clampedInt == 0)
        #expect(1e300.clampedInt == Int.max)
        #expect((-1e300).clampedInt == Int.min)
        #expect((-3.7).clampedInt == -3)
        #expect(Double.nan.clampedUInt32 == 0)
        #expect((-1.0).clampedUInt32 == 0)
        #expect(1e20.clampedUInt32 == UInt32.max)
        #expect(12.9.clampedUInt32 == 12)
        #expect(Double.nan.compactText == "nan")
        #expect((-Double.infinity).compactText == "-inf")
        #expect(1e300.compactText == "1e+300")
        #expect((-0.0).compactText == "0")
        #expect(3.25.compactText == "3.2" || 3.25.compactText == "3.3")
        #expect(Double.infinity.finiteClamped(5) == 0)
        #expect(1e9.finiteClamped(5) == 5)
    }

    @Test("lock-screen signature: the probe's lock screen matches, the home screen does not")
    func lockSignature() {
        let f = Rect(x: 0, y: 0, width: 10, height: 10)
        let locked = RawElement(elementType: T.application, frame: full, children: [
            RawElement(elementType: T.other, identifier: "jindo-container-view:1,client-identifier:com.apple.springboard,element-identifier:systemApertureElementIdentifierLock", frame: f),
        ])
        let swipe = RawElement(elementType: T.application, frame: full, children: [
            RawElement(elementType: T.other, label: "Swipe up to unlock", identifier: "regular.view", frame: f),
        ])
        let home = RawElement(elementType: T.application, frame: full, children: [
            RawElement(elementType: T.icon, label: "Settings", identifier: "Settings", frame: f),
            RawElement(elementType: T.other, label: "Unlock the potential", frame: f),
        ])
        #expect(LockScreenSignature.matches(locked))
        #expect(LockScreenSignature.matches(swipe))
        #expect(!LockScreenSignature.matches(home))
        #expect(!LockScreenSignature.matches(loginSnapshot))
    }

    @Test("subtree focus: found, readable but none, unreadable")
    func subtreeFocus() {
        #expect(loginSnapshot.subtreeFocus == true)
        let none = raw(T.window, full, [raw(T.textField, "A", Rect(x: 0, y: 0, width: 10, height: 10), focus: false)])
        #expect(none.subtreeFocus == false)
        #expect(raw(T.window, full).subtreeFocus == nil)
    }

    @Test("dumps are readable and carry the raw type numbers")
    func dumps() {
        let result = UiTreeBuilder.build(loginSnapshot, screenSize: Size(width: 393, height: 852))
        let typed = UiTreeBuilder.dump(result.root)
        #expect(typed.contains(#"    SecureTextField "Password" placeholder="Password" id=login.password {{16, 240}, {361, 44}} [focused, secure, filled]"#))
        #expect(typed.contains(#"Button "Sign In" id=login.submit {{16, 300}, {361, 50}} [disabled]"#))
        #expect(typed.contains("[hidden]"))
        #expect(!typed.contains("••"))
        let rawDump = UiTreeBuilder.dump(loginSnapshot)
        #expect(rawDump.hasPrefix("Application(2) label=\"Jarvis\""))
        #expect(rawDump.contains("SecureTextField(50)"))
        #expect(rawDump.contains("[focus]"))
        #expect(rawDump.contains("focus=?"))
    }

    @Test("a converted tree drives the real core through Event.observed")
    func typedTreeThroughCore() async throws {
        let built = UiTreeBuilder.build(loginSnapshot, screenSize: Size(width: 393, height: 852))
        let phone = StaticTreePhone(root: built.root, keyboard: built.keyboardVisible)
        let model = FakeModel { request, _ in
            // The typed tree keeps "disabled", which runner text cannot carry.
            #expect(request.user.contains(#"Button "Sign In" (disabled)"#))
            #expect(request.user.contains(#"SecureTextField "Password" (focused)"#))
            #expect(request.user.contains("Keyboard: visible"))
            #expect(!request.user.contains("••"))
            return #"{"thought":"seen","action":"done","summary":"read the screen"}"#
        }
        var h = Harness()
        h.model = model
        let config = try SessionConfigBuilder.make(capabilities: model.capabilities)
        let driver = try SessionDriver(
            config: config, task: TaskSpec(id: "typed", text: "Read the login screen"), memoryJSON: "",
            dependencies: DriverDependencies(runner: phone, model: model, tools: h.tools, human: h.gate, memory: h.memory, screenshots: h.screenshots)
        )
        let result = await driver.run()
        #expect(result.outcome.status == .success)
        #expect(model.callCount == 1)
    }
}

/// A runner that always shows one typed tree.
final class StaticTreePhone: PhoneRunner {
    let root: UiNode
    let keyboard: Bool

    init(root: UiNode, keyboard: Bool = false) {
        self.root = root
        self.keyboard = keyboard
    }

    func snapshot(includeScreenshot: Bool) async throws -> RunnerObservation {
        RunnerObservation(root: root, appBundleId: "dev.jarvis.app", appName: "Jarvis",
                          screenSize: Size(width: 393, height: 852), keyboardVisible: keyboard)
    }

    func perform(_ command: RunnerCommand) async throws -> RunnerResult {
        RunnerResult(ok: true, error: nil)
    }
}
