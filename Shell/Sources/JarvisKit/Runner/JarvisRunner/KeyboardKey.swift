import Foundation
import JarvisCore

/// A key of the software keyboard that the core wants touched where it saw it
/// (`RunnerCommand.touchKey`).
///
/// The keyboard belongs to the app in front, which can put it away at any moment, also because
/// of the key before. The same point is then one of the app's own controls, and nobody was asked
/// about that one. So the runner reads the keyboard directly before every such touch.
public enum KeyboardKey {
    /// Whether the key `name` lies at this point of `keyboard`: its label, or iOS's identifier
    /// for one that types no letter. Upper and lower case are different keys.
    public static func lies(_ name: String, atX x: Double, y: Double, in keyboard: RawElement) -> Bool {
        guard keyboard.elementType == XCUIElementTypeCode.keyboard, !name.isEmpty else { return false }
        var stack = [keyboard]
        while let e = stack.popLast() {
            let isKey = e.elementType == XCUIElementTypeCode.key || e.elementType == XCUIElementTypeCode.button
            if isKey, e.isEnabled, e.label == name || e.identifier == name,
               x >= e.frame.x, x < e.frame.x + e.frame.width, y >= e.frame.y, y < e.frame.y + e.frame.height {
                return true
            }
            stack.append(contentsOf: e.children)
        }
        return false
    }
}

extension RunnerResult {
    /// The key to touch is not at its place on the keyboard any more; nothing was carried out.
    public static let keyGone = RunnerResult(
        ok: false, error: "not carried out: that key of the keyboard is not there any more", failure: .stale
    )
}
