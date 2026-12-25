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

    /// Every line of code of the app and its Live Activity that matches, without comments.
    private func lines(matching pattern: String) throws -> [Line] {
        let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("App")
        var found: [Line] = []
        for folder in ["Jarvis", "JarvisActivity"] {
            let root = app.appendingPathComponent(folder)
            let files = try #require(FileManager.default.enumerator(atPath: root.path)).compactMap { $0 as? String }
                .filter { $0.hasSuffix(".swift") && !$0.hasPrefix("Playground/") }
            #expect(!files.isEmpty, "no sources in \(root.path)")
            for file in files {
                let text = try String(contentsOf: root.appendingPathComponent(file), encoding: .utf8)
                for (index, line) in text.components(separatedBy: "\n").enumerated()
                    where line.range(of: pattern, options: .regularExpression) != nil {
                    let code = line.trimmingCharacters(in: .whitespaces)
                    if !code.hasPrefix("//") { found.append(Line(file: "\(folder)/\(file)", number: index + 1, text: code)) }
                }
            }
        }
        return found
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
}
