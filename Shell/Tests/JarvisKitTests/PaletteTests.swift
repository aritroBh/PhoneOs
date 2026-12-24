import Foundation
import Testing
@testable import JarvisKit

/// The contrast of the app's colours by the WCAG 2.2 formula: 4.5:1 for text (1.4.3), 3:1 for
/// icons and for the edge of a control that shows nothing else (1.4.11). With Increase Contrast
/// on, text reaches 7:1 (1.4.6) and every edge 3:1.
@Suite("Palette contrast")
struct PaletteTests {
    private typealias RGB = [Double]

    private static func rgb(_ hex: UInt32) -> RGB {
        [Double((hex >> 16) & 0xFF), Double((hex >> 8) & 0xFF), Double(hex & 0xFF)].map { $0 / 255 }
    }

    /// `color` laid over `ground`.
    private static func laid(_ color: PaletteColor, on ground: RGB, strong: Bool) -> RGB {
        let alpha = strong ? color.strongOpacity : color.opacity
        return zip(rgb(strong ? color.strongHex : color.hex), ground).map { $0 * alpha + $1 * (1 - alpha) }
    }

    private static func luminance(_ c: RGB) -> Double {
        let linear = c.map { $0 <= 0.04045 ? $0 / 12.92 : pow(($0 + 0.055) / 1.055, 2.4) }
        return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
    }

    static func contrast(_ a: [Double], _ b: [Double]) -> Double {
        let (x, y) = (luminance(a), luminance(b))
        return (max(x, y) + 0.05) / (min(x, y) + 0.05)
    }

    private static let plain: [(String, PaletteColor)] = [
        ("ground", Palette.ground), ("surface", Palette.surface), ("raised", Palette.raised), ("raisedHigh", Palette.raisedHigh),
        ("sheet", Palette.sheet), ("well", Palette.well), ("secondaryFill", Palette.secondaryFill),
    ]

    /// The tinted cards on what they lie on.
    private static let tinted: [(String, PaletteColor, PaletteColor)] = [
        ("warningFill on ground", Palette.warningFill, Palette.ground), ("warningFill on surface", Palette.warningFill, Palette.surface),
        ("warningFill on sheet", Palette.warningFill, Palette.sheet), ("errorFill on ground", Palette.errorFill, Palette.ground),
        ("errorFill on surface", Palette.errorFill, Palette.surface),
    ]

    private static func grounds(strong: Bool, tintedToo: Bool) -> [(String, RGB)] {
        plain.map { ($0.0, rgb($0.1.hex)) }
            + (tintedToo ? tinted.map { ($0.0, laid($0.1, on: rgb($0.2.hex), strong: strong)) } : [])
    }

    @Test("text reaches 4.5:1 on every surface it is used on, 7:1 with Increase Contrast", arguments: [false, true])
    func text(strong: Bool) {
        let texts: [(String, PaletteColor, tintedToo: Bool)] = [
            ("textPrimary", Palette.textPrimary, true), ("textSoft", Palette.textSoft, true),
            ("textSecondary", Palette.textSecondary, true), ("textTertiary", Palette.textTertiary, false),
            ("warning", Palette.warning, true), ("errorText", Palette.errorText, true),
        ]
        for (name, color, tintedToo) in texts {
            for (ground, below) in Self.grounds(strong: strong, tintedToo: tintedToo) {
                let ratio = Self.contrast(Self.laid(color, on: below, strong: strong), below)
                #expect(ratio >= (strong ? 7 : 4.5), "\(name) on \(ground): \(ratio)")
            }
        }
        for (fill, color) in [("white", Palette.textPrimary), ("tally", Palette.tally)] {
            let below = Self.laid(color, on: [0, 0, 0], strong: strong)
            #expect(Self.contrast(Self.rgb(Palette.textOnFill.hex), below) >= 7, "textOnFill on \(fill)")
        }
    }

    @Test("icons and status colours reach 3:1 on every plain surface", arguments: [false, true])
    func icons(strong: Bool) {
        let icons: [(String, PaletteColor)] = [
            ("textUnavailable", Palette.textUnavailable), ("tally", Palette.tally), ("warning", Palette.warning),
            ("error", Palette.error), ("connected", Palette.connected),
        ]
        for (name, color) in icons {
            for (ground, below) in Self.grounds(strong: strong, tintedToo: false) {
                let ratio = Self.contrast(Self.laid(color, on: below, strong: strong), below)
                #expect(ratio >= 3, "\(name) on \(ground): \(ratio)")
            }
        }
    }

    @Test("an empty text field can be seen; with Increase Contrast every edge can")
    func edges() {
        // A field's own fill, on the inside of its edge.
        let field = Self.rgb(Palette.well.hex)
        #expect(Self.contrast(Self.laid(Palette.fieldBezel, on: field, strong: false), field) >= 3)
        for (name, edge) in [("bezel", Palette.bezel), ("controlBezel", Palette.controlBezel), ("fieldBezel", Palette.fieldBezel)] {
            for (ground, below) in Self.plain.map({ ($0.0, Self.rgb($0.1.hex)) }) {
                let ratio = Self.contrast(Self.laid(edge, on: below, strong: true), below)
                #expect(ratio >= 3, "\(name) on \(ground), Increase Contrast: \(ratio)")
            }
        }
    }
}
