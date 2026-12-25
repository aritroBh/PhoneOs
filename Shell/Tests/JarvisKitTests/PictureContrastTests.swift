import Testing
@testable import JarvisKit

/// The contrast the screen gallery measures in its pictures.
@Suite("Contrast in a picture")
struct PictureContrastTests {
    /// A strip of pixels: so many of each colour, one after the other.
    private static func picture(_ colours: (UInt32, Int)...) -> [UInt8] {
        colours.flatMap { hex, count in
            (0..<count).flatMap { _ in [UInt8(hex >> 16 & 0xFF), UInt8(hex >> 8 & 0xFF), UInt8(hex & 0xFF), 255] }
        }
    }

    /// To two digits after the point.
    private static func rounded(_ value: Double) -> Double { (value * 100).rounded() / 100 }

    @Test("black and white have 21:1, the same colour twice 1:1")
    func ends() {
        #expect(Self.rounded(PictureContrast.ratio(rgba: Self.picture((0x000000, 900), (0xFFFFFF, 100)))) == 21)
        #expect(PictureContrast.ratio(rgba: Self.picture((0x18181A, 1_000))) == 1)
        #expect(PictureContrast.ratio(rgba: []) == 1)
    }

    /// The same as `PaletteTests` computes for the token on its surface.
    @Test("words in a token's colour have the ratio of the token")
    func tokens() {
        let words = Palette.textTertiary.hex, ground = Palette.surface.hex
        // The edge of a letter lies between the two colours.
        let measured = PictureContrast.ratio(rgba: Self.picture((ground, 900), (0x505052, 60), (words, 40)))
        #expect(measured == PictureContrast.ratio(PictureContrast.luminance(words), PictureContrast.luminance(ground)))
        #expect(Self.rounded(measured) == 5.48)
    }

    @Test("dark words on a light fill are measured from the fill")
    func darkOnLight() {
        let measured = PictureContrast.ratio(rgba: Self.picture((0xFAFAFA, 700), (0x0E0E0F, 300)))
        #expect(measured > 18)
    }

    @Test("a stray pixel is no word: what cannot be read stays a finding")
    func strayPixel() {
        // One white pixel among 10,000, over words that are hardly lighter than their ground.
        let measured = PictureContrast.ratio(rgba: Self.picture((0x18181A, 9_000), (0x303032, 999), (0xFFFFFF, 1)))
        #expect(measured < 1.5, "\(measured)")
    }
}
