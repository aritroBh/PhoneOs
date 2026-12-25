import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@Suite("A key is touched only while it lies where it was seen")
struct KeyboardKeyTests {
    private func key(_ label: String, x: Double, id: String = "", type: UInt = XCUIElementTypeCode.key, enabled: Bool = true) -> RawElement {
        RawElement(elementType: type, label: label, identifier: id, frame: Rect(x: x, y: 660, width: 40, height: 50), isEnabled: enabled)
    }

    /// Nested as iOS does it.
    private func keyboard(_ keys: [RawElement], type: UInt = XCUIElementTypeCode.keyboard) -> RawElement {
        let frame = Rect(x: 0, y: 650, width: 440, height: 240)
        let row = RawElement(elementType: XCUIElementTypeCode.other, frame: frame, children: keys)
        return RawElement(elementType: type, frame: frame, children: [row])
    }

    @Test("the key with this name, and no other at its place")
    func there() {
        let keys = keyboard([
            key("q", x: 0), key("e", x: 80), key("shift", x: 120, id: "shift", type: XCUIElementTypeCode.button),
            key("Leerzeichen", x: 160, id: "space"),
        ])
        #expect(KeyboardKey.lies("q", atX: 20, y: 685, in: keys))
        #expect(KeyboardKey.lies("shift", atX: 140, y: 685, in: keys))
        #expect(KeyboardKey.lies("space", atX: 180, y: 685, in: keys), "by iOS's identifier, whatever the language calls it")
        #expect(!KeyboardKey.lies("q", atX: 100, y: 685, in: keys), "it is elsewhere")
        #expect(!KeyboardKey.lies("w", atX: 20, y: 685, in: keys), "another key is there")
        #expect(!KeyboardKey.lies("Q", atX: 20, y: 685, in: keys), "Shift is off: this key types a small letter")
        #expect(!KeyboardKey.lies("", atX: 60, y: 685, in: keys))
    }

    @Test("what an app shows where the keyboard was is no key, whatever it is called")
    func gone() {
        let look = [key("e", x: 80, type: XCUIElementTypeCode.button)]
        #expect(!KeyboardKey.lies("e", atX: 100, y: 685, in: keyboard(look, type: XCUIElementTypeCode.other)))
        #expect(!KeyboardKey.lies("e", atX: 100, y: 685, in: keyboard([])))
        #expect(!KeyboardKey.lies("e", atX: 100, y: 685, in: keyboard([key("e", x: 80, enabled: false)])))
        #expect(!RunnerResult.keyGone.ok)
        #expect(RunnerResult.keyGone.failure == .stale)
    }
}
