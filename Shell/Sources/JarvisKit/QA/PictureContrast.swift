import Foundation

/// The contrast of words with what is behind them, measured in a picture of the screen.
///
/// Xcode's accessibility audit estimates it and is often wrong: of some 140 texts and buttons
/// it reported on 24 December 2026, none that was in sight had less than 4.5:1 in the
/// picture itself. So the screen gallery measures what the audit reports (`ScreenChecks`).
public enum PictureContrast {
    /// One pixel in so many has to have a colour before it counts as the words' own. Letters are
    /// smoothed at their edges, so their full colour covers little; a stray pixel is not a word.
    static let share = 500

    /// The ratio of WCAG 2.2, from 1 (nothing to see) to 21 (white on black), in a part of a
    /// picture: four bytes for each pixel, red, green, blue and one that is not looked at.
    ///
    /// The ground is the commonest colour. The words have the colour that is farthest from it.
    public static func ratio(rgba pixels: [UInt8]) -> Double {
        var counts: [UInt32: Int] = [:]
        for i in stride(from: 0, to: pixels.count - pixels.count % 4, by: 4) {
            let colour = UInt32(pixels[i]) << 16 | UInt32(pixels[i + 1]) << 8 | UInt32(pixels[i + 2])
            counts[colour, default: 0] += 1
        }
        // The same picture always gives the same ground, also when two colours are as common.
        guard let ground = counts.max(by: { ($0.value, $0.key) < ($1.value, $1.key) })?.key else { return 1 }
        let light = luminance(ground)
        let byDistance = counts.map { (ratio: ratio(luminance($0.key), light), count: $0.value) }.sorted { $0.ratio > $1.ratio }
        let needed = max(1, pixels.count / 4 / share)
        var seen = 0
        for colour in byDistance {
            seen += colour.count
            if seen >= needed { return colour.ratio }
        }
        return 1
    }

    /// WCAG's contrast ratio of two luminances.
    public static func ratio(_ a: Double, _ b: Double) -> Double { (max(a, b) + 0.05) / (min(a, b) + 0.05) }

    /// WCAG's relative luminance of 0xRRGGBB in sRGB.
    public static func luminance(_ hex: UInt32) -> Double {
        func linear(_ byte: UInt32) -> Double {
            let c = Double(byte & 0xFF) / 255
            return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * linear(hex >> 16) + 0.7152 * linear(hex >> 8) + 0.0722 * linear(hex)
    }
}
