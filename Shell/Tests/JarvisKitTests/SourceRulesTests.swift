import Foundation
import Testing

/// Design rules of the app's screens that their source shows. Nothing else finds a slip early: the
/// screens compile on a Mac only, and Xcode's audit of text sizes also reports what does grow
/// (`ScreenChecks`).
@Suite("The screens' source keeps the design rules")
struct SourceRulesTests {
    private struct Line: CustomStringConvertible {
        var file: String
        var number: Int
        var text: String
        var description: String { "\(file):\(number) \(text)" }
    }

    /// The source files of the app and its Live Activity, by name, as lines.
    private func sources() throws -> [(name: String, lines: [String])] {
        let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("App")
        return try ["Jarvis", "JarvisActivity"].flatMap { folder in
            let root = app.appendingPathComponent(folder)
            let files = try #require(FileManager.default.enumerator(atPath: root.path)).compactMap { $0 as? String }
                .filter { $0.hasSuffix(".swift") && !$0.hasPrefix("Playground/") }
            #expect(!files.isEmpty, "no sources in \(root.path)")
            return try files.map { file in
                let text = try String(contentsOf: root.appendingPathComponent(file), encoding: .utf8)
                return (name: "\(folder)/\(file)", lines: text.components(separatedBy: "\n"))
            }
        }
    }

    /// Every line of code that matches, without comments.
    private func lines(matching pattern: String) throws -> [Line] {
        try sources().flatMap { file in
            file.lines.enumerated().compactMap { index, line in
                guard line.range(of: pattern, options: .regularExpression) != nil else { return nil }
                let code = line.trimmingCharacters(in: .whitespaces)
                return code.hasPrefix("//") ? nil : Line(file: file.name, number: index + 1, text: code)
            }
        }
    }

    @Test("a font of a fixed size is only in the drawings of a phone, and in the icons, which scale themselves")
    func fontsGrow() throws {
        let drawings = ["Jarvis/Design/Theme.swift", "Jarvis/Design/JarvisIcon.swift", "Jarvis/Views/LiveScreenView.swift"]
        let fixed = try lines(matching: #"\.system\(size:|\.custom\("#).filter { !drawings.contains($0.file) }
        #expect(fixed.isEmpty, "these stay small when the owner chose large text: \(fixed)")
    }

    @Test("colours come from the palette, whose contrast is tested")
    func coloursAreTokens() throws {
        let named = "(red|green|orange|yellow|blue|gray|pink|purple|white|secondary|tertiary|primary)"
        let own = try lines(matching: #"Color\."# + named + #"\b|foregroundStyle\(\."# + named + #"\)|Color\((red|white|hue):"#)
            // A camera finds a QR code by its white edge.
            .filter { !($0.file == "Jarvis/Views/RemoteControlView.swift" && $0.text.hasSuffix(".fill(Color.white))")) }
        #expect(own.isEmpty, "not in Palette: \(own)")
    }

    /// `withMotion` leaves the movement out while Reduce Motion is on; the pulsing dot in
    /// `Components` asks for the setting itself.
    @Test("a screen moves only through withMotion, so Reduce Motion stops it")
    func motionCanBeReduced() throws {
        let own = try lines(matching: #"withAnimation\(|\.repeatForever|\.symbolEffect\("#)
            .filter { !["Jarvis/Design/Theme.swift", "Jarvis/Design/Components.swift"].contains($0.file) }
        #expect(own.isEmpty, "these also move with Reduce Motion on: \(own)")
    }

    /// iOS asks for every change of an address in use (`SettingsChange.loosened`), and typed into
    /// the settings each key would be one. The first keys can also name another computer.
    @Test("the address of a server or a runner is not typed straight into the settings")
    func addressesCountWhenTyped() throws {
        let fields = try lines(matching: #"\$model\.settings\.(modelBaseURL|runnerBaseURL)"#)
        #expect(fields.count == 2 && fields.allSatisfy { $0.text.hasPrefix("AddressField(") }, "\(fields)")
    }

    /// A sheet lies over the page that says why a change was refused.
    @Test("a sheet with settings on it says why a change came to nothing, and a form closes only once its change counts")
    func refusalsAreSeen() throws {
        for file in ["Jarvis/Views/Setup/SetupPages.swift", "Jarvis/Views/ConnectionsView.swift"] {
            #expect(try lines(matching: #"\.saysRefusedChanges\(\)"#).contains { $0.file == file }, "\(file) does not")
        }
        let form = try #require(try sources().first { $0.name == "Jarvis/Views/ConnectionsView.swift" }).lines.joined(separator: "\n")
        let save = try #require(form.range(of: #"private func save\(\) \{[^}]*\}"#, options: .regularExpression))
        #expect(!form[save].contains("dismiss()"), "iOS has not answered yet")
    }

    /// iOS's question names one use of the camera (`NSCameraUsageDescription`), so one place opens
    /// it. "Hey Jarvis" and the silence that keeps a task going need the app's audio session as it
    /// is; whether a camera without a microphone would touch it nobody has seen, so it is told not to.
    @Test("only the pairing scanner opens the camera, and it leaves the audio session alone")
    func oneCamera() throws {
        let scanner = "Jarvis/Platform/PairingCamera.swift"
        #expect(try Set(lines(matching: #"AVCaptureSession\(\)|AVCaptureDeviceInput\(|requestAccess\(for: \.video"#).map(\.file)) == [scanner])
        #expect(try lines(matching: "automaticallyConfiguresApplicationAudioSession = false").map(\.file) == [scanner])
    }

    /// iOS 27 gives a container's identifier to the buttons in it, in place of their own: the UI
    /// tests found no "ask.rulesReviewed" in the card "ask.settingsProblem", and Jarvis's own
    /// runner would not either. A container says first that its parts stay what they are
    /// (`.accessibilityElement(children: .contain)`), or the identifier goes on its text.
    @Test("no container takes the identifiers of what is in it")
    func partsKeepTheirIdentifiers() throws {
        for file in try sources() {
            for (index, line) in file.lines.enumerated()
                where line.trimmingCharacters(in: .whitespaces).hasPrefix(".accessibilityIdentifier(") {
                guard let container = Self.container(ofModifierAt: index, in: file.lines), !container.keepsItsParts else { continue }
                let parts = container.content.filter {
                    $0.range(of: #"^\s*[^/\s].*(accessibilityIdentifier\(|identifier: )"#, options: .regularExpression) != nil
                }
                #expect(parts.isEmpty, "\(file.name):\(index + 1) \(line) hides \(parts)")
            }
        }
    }

    @Test("the search for such containers finds one")
    func findsAContainer() throws {
        let card = """
                VStack(spacing: 8) {
                    Text("Damaged")
                    Button("Read") {}
                        .accessibilityIdentifier("ask.reviewed")
                }
                .overlay {
                    Rectangle()
                }
                .padding(12)
                .accessibilityIdentifier("ask.problem")
        """.components(separatedBy: "\n")
        let found = try #require(Self.container(ofModifierAt: card.count - 1, in: card))
        #expect(!found.keepsItsParts && found.content.contains { $0.contains("ask.reviewed") })
        #expect(Self.container(ofModifierAt: 3, in: card) == nil, "a button is no container")
        var kept = card
        kept.insert("        .accessibilityElement(children: .contain)", at: card.count - 1)
        #expect(Self.container(ofModifierAt: kept.count - 1, in: kept)?.keepsItsParts == true)
    }

    /// What the modifier in line `index` is on, when that is a view that holds others: the lines in
    /// its braces, and whether `.accessibilityElement` stands before the modifier. Found by the
    /// indentation, which is the same for a view, its closing brace and its modifiers.
    private static func container(ofModifierAt index: Int, in lines: [String]) -> (content: [String], keepsItsParts: Bool)? {
        func indent(_ line: String) -> Int { line.prefix { $0 == " " }.count }
        func code(_ line: String) -> String { line.trimmingCharacters(in: .whitespaces) }
        func closes(_ line: String) -> Bool { ["}", ")", "]"].contains(code(line).first) }
        let level = indent(lines[index])
        var keeps = false
        var at = index - 1
        while at >= 0 {
            let line = lines[at]
            if code(line).isEmpty || indent(line) > level || code(line).hasPrefix("//") { at -= 1; continue }
            guard indent(line) == level else { return nil }
            if code(line).hasPrefix(".") {
                keeps = keeps || code(line).hasPrefix(".accessibilityElement(")
                at -= 1
                continue
            }
            guard closes(line) else { return nil }
            var head = at - 1
            while head >= 0, code(lines[head]).isEmpty || indent(lines[head]) > level || closes(lines[head]) { head -= 1 }
            guard head >= 0 else { return nil }
            let opening = code(lines[head])
            // A modifier with braces of its own: the view is further up.
            if opening.hasPrefix(".") {
                keeps = keeps || opening.hasPrefix(".accessibilityElement(")
                at = head - 1
                continue
            }
            // A control is one element with what is in it.
            let controls = #"\b(Button|Toggle|NavigationLink|Menu|Picker|Label|TextField|DatePicker|Slider|Stepper)\b"#
            guard opening.components(separatedBy: "{")[0].range(of: controls, options: .regularExpression) == nil else { return nil }
            return (Array(lines[(head + 1)..<at]), keeps)
        }
        return nil
    }
}
