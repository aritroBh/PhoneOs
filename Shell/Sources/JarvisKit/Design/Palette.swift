import Foundation

/// The app's colours as plain values, so their contrast is computed and tested on Linux
/// (`PaletteTests`). `Theme` in the app turns them into SwiftUI colours; views use those.
///
/// Quiet graphite surfaces and white text; a colour only ever means a state, and the one
/// accent ("tally") only appears while Jarvis is acting.
public enum Palette {
    // MARK: Surfaces
    public static let ground = PaletteColor(0x0E0E0F)
    public static let surface = PaletteColor(0x18181A)
    public static let raised = PaletteColor(0x1D1D20)
    public static let raisedHigh = PaletteColor(0x242427)
    public static let sheet = PaletteColor(0x1C1C1F)
    public static let well = PaletteColor(0x131315)
    public static let secondaryFill = PaletteColor(0x1F1F22)
    public static let secondaryFillPressed = PaletteColor(0x2A2A2E)

    // MARK: Text and icons
    public static let textPrimary = PaletteColor(0xFAFAFA)
    public static let textSoft = PaletteColor(0xC9C9C9, strong: 0xEDEDED)
    public static let textSecondary = PaletteColor(0xA6A6A6, strong: 0xD6D6D6)
    /// Not on a tinted card that lies on a surface or a sheet (4.0:1 there).
    public static let textTertiary = PaletteColor(0x8F8F8F, strong: 0xC4C4C4)
    /// An icon of something that is not there or cannot be used now. Never for text.
    public static let textUnavailable = PaletteColor(0x707074, strong: 0x9C9CA0)
    /// Text and icons on the white and the orange fill.
    public static let textOnFill = PaletteColor(0x0E0E0F)

    // MARK: State
    /// Acting: the only accent.
    public static let tally = PaletteColor(0xFF7A1A, strong: 0xFF9A4D)
    /// Needs you, or a warning.
    public static let warning = PaletteColor(0xFFCE2F)
    public static let warningFill = PaletteColor(0xFFCE2F, opacity: 0.12)
    /// Blocked, or an error.
    public static let error = PaletteColor(0xFF705D, strong: 0xFF8E7E)
    public static let errorText = PaletteColor(0xFF8E7E, strong: 0xFFB0A5)
    public static let errorFill = PaletteColor(0xFF705D, opacity: 0.14)
    /// Connected, or done.
    public static let connected = PaletteColor(0x7BC862, strong: 0x96DE7E)

    // MARK: Edges (1 px inside a shape)
    /// Around a card: decoration, the card's own fill sets it apart.
    public static let bezel = PaletteColor(0xFFFFFF, opacity: 0.08, strongOpacity: 0.45)
    /// Around a button whose words say what it is.
    public static let controlBezel = PaletteColor(0xFFFFFF, opacity: 0.10, strongOpacity: 0.55)
    /// Around a text field: an empty one shows nothing else, so its edge must be seen (3:1).
    public static let fieldBezel = PaletteColor(0xFFFFFF, opacity: 0.38, strongOpacity: 0.65)
}

/// One colour in its two strengths: the ordinary one, and the one for the phone's Increase
/// Contrast setting (the same where nothing else is given).
public struct PaletteColor: Sendable, Equatable {
    /// 0xRRGGBB, sRGB.
    public var hex: UInt32
    public var opacity: Double
    public var strongHex: UInt32
    public var strongOpacity: Double

    public init(_ hex: UInt32, opacity: Double = 1, strong: UInt32? = nil, strongOpacity: Double? = nil) {
        self.hex = hex
        self.opacity = opacity
        self.strongHex = strong ?? hex
        self.strongOpacity = strongOpacity ?? opacity
    }
}
