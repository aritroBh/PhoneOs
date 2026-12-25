import Accessibility
import SwiftUI
import UIKit
// The Live Activity's extension compiles this file too. It does not link JarvisKit; there the
// palette's source is one of its own files (project.yml).
#if !JARVIS_ACTIVITY_EXTENSION
import JarvisKit
#endif

/// Every colour, radius, size and duration the views use. Quiet graphite UI: colour only
/// means state, and the one accent ("tally") appears only while Jarvis is acting.
/// Views use these tokens only, never literals. The colours' values, and the test of their
/// contrast, are in JarvisKit (`Palette`).
enum Theme {
    // MARK: Surfaces
    static let ground = Color(Palette.ground)
    static let surface = Color(Palette.surface)
    static let raised = Color(Palette.raised)
    static let raisedHigh = Color(Palette.raisedHigh)
    static let sheet = Color(Palette.sheet)
    static let well = Color(Palette.well)

    // MARK: Text
    static let textPrimary = Color(Palette.textPrimary)
    static let textSecondary = Color(Palette.textSecondary)
    static let textTertiary = Color(Palette.textTertiary)
    static let textSoft = Color(Palette.textSoft)
    /// The icon of a way or option that is not available. Never for text.
    static let textUnavailable = Color(Palette.textUnavailable)

    // MARK: State
    /// Acting (the only accent).
    static let tally = Color(Palette.tally)
    /// Needs you / warning.
    static let warning = Color(Palette.warning)
    static let warningFill = Color(Palette.warningFill)
    /// Blocked / error.
    static let error = Color(Palette.error)
    static let errorText = Color(Palette.errorText)
    static let errorFill = Color(Palette.errorFill)
    /// Connected / success.
    static let connected = Color(Palette.connected)

    // MARK: Controls
    static let primaryFill = Color(Palette.textPrimary)
    static let primaryText = Color(Palette.textOnFill)
    static let secondaryFill = Color(Palette.secondaryFill)
    static let secondaryFillPressed = Color(Palette.secondaryFillPressed)

    // MARK: Bezel (1 px inner stroke; no shadows, gradients or blur on cards)
    static let bezel = Color(Palette.bezel)
    static let controlBezel = Color(Palette.controlBezel)
    static let fieldBezel = Color(Palette.fieldBezel)
    static let bezelWidth: CGFloat = 1

    // MARK: Radii (continuous corners)
    static let radiusInner: CGFloat = 6
    static let radiusSmallTile: CGFloat = 7
    static let radiusField: CGFloat = 14
    /// Chips: round ends up to 36 pt of height, a rounded box when large text makes them taller.
    static let radiusChip: CGFloat = 18
    static let radiusElement: CGFloat = 10
    static let radiusButton: CGFloat = 16
    static let radiusCard: CGFloat = 20
    static let radiusComposer: CGFloat = 28
    static let radiusSheet: CGFloat = 28

    // MARK: Spacing and sizes
    static let gutter: CGFloat = 16
    static let gap: CGFloat = 12
    static let gapSmall: CGFloat = 8
    static let minTarget: CGFloat = 44
    static let composerHeight: CGFloat = 56
    static let buttonHeight: CGFloat = 52
    static let statusTile: CGFloat = 32
    static let rowTile: CGFloat = 36
    static let skillTile: CGFloat = 40
    static let heroTile: CGFloat = 56
    static let appMiniTile: CGFloat = 24
    static let filterHeight: CGFloat = 36
    /// A button at the end of a bar ("Stop"), as wide as its word at the normal text size needs.
    static let barButtonWidth: CGFloat = 104
    static let dot: CGFloat = 8
    /// How far text fades out where it scrolls behind a bar: about one line.
    static let edgeFade: CGFloat = 16
    /// A small icon in front of a row's text gets this much width, so the texts of rows under
    /// each other begin at one line (the widest, a speech bubble, needs 22 pt).
    static let iconColumn: CGFloat = 24

    // MARK: Icon size roles (Astryx iconography), at the normal text size
    static let iconCompact: CGFloat = 12
    static let iconStandard: CGFloat = 16
    static let iconProminent: CGFloat = 20
    static let iconDisplay: CGFloat = 24
    /// Icons grow with the text up to this factor: a 16 pt icon then still fits its 32 pt tile.
    static let iconGrowth: CGFloat = 1.75

    // MARK: Type
    // Text styles, never fixed sizes, so all text follows the size the owner chose in Settings.
    // The numbers are the sizes at the normal setting.
    /// 34 pt
    static let largeTitle = Font.system(.largeTitle, weight: .semibold)
    static let largeTitleTracking: CGFloat = -0.85 // -0.025 em at 34 pt
    /// 28 pt
    static let runTitle = Font.system(.title, weight: .semibold)
    static let runTitleTracking: CGFloat = -0.7
    /// 28 pt
    static let detailTitle = Font.system(.title, weight: .semibold)
    static let detailTitleTracking: CGFloat = -0.6
    /// 22 pt
    static let question = Font.system(.title2, weight: .semibold)
    /// 17 pt
    static let skillTitle = Font.system(.headline)
    /// 16 pt
    static let rowTitle = Font.system(.callout, weight: .semibold)
    /// 16 pt: what the owner types
    static let field = Font.system(.callout)
    /// 15 pt
    static let body = Font.system(.subheadline)
    /// 13 pt
    static let meta = Font.system(.footnote)
    static let sectionLabel = Font.system(.footnote, weight: .semibold)
    /// 12 pt
    static let mono = Font.system(.caption, design: .monospaced)
    /// 11 pt
    static let monoSmall = Font.system(.caption2, design: .monospaced)
    /// 28 pt: the six numbers to compare on two devices
    static let checkNumbers = Font.system(.title, design: .monospaced, weight: .semibold)
    /// 20 pt: the pairing code
    static let pairingCode = Font.system(.title3, design: .monospaced, weight: .semibold)

    // MARK: Live view (the phone-shaped viewer and its cursor)
    static let viewerMaxHeight: CGFloat = 440
    static let viewerBezel: CGFloat = 7
    static let viewerOuterRadius: CGFloat = 30
    static let viewerScreenRadius: CGFloat = 23
    static let cursorHeight: CGFloat = 22
    /// Fixed sizes: these two are part of a drawing of a phone, smaller than the phone it shows.
    static let cursorTagFont = Font.system(size: 11, weight: .semibold)
    static let wireframeLabelMax: CGFloat = 10
    /// Smaller cannot be read.
    static let wireframeLabelMin: CGFloat = 7
    /// In a box this wide about ten letters fit: words that are cut there still say something.
    static let wireframeCutWidth: CGFloat = 50
    /// What the arrow and its name take to the right of the arrow's tip.
    static let cursorRoom: CGFloat = 64
    static let rippleStart: CGFloat = 14
    static let rippleGrowth: CGFloat = 40
    static let pressRing: CGFloat = 40
    static let swipeTrailWidth: CGFloat = 8
    /// The approval sheet's picture of the screen at most this tall (it shrinks first on a
    /// small sheet).
    static let approvalPreviewMaxHeight: CGFloat = 300
    /// Below this the outlined control can no longer be made out: the sheet grows instead.
    static let approvalPreviewMinHeight: CGFloat = 120
    /// Its height in a sheet whose question scrolls.
    static let approvalPreviewScrollingHeight: CGFloat = 220

    // MARK: Motion (ease-out; Reduce Motion disables movement)
    static let fast = Animation.easeOut(duration: 0.125)
    static let medium = Animation.easeOut(duration: 0.3)
    static let pulsePeriod: Double = 1.4
    /// How long `strayTapGuard` holds a new control back. iOS takes two taps for one double tap
    /// when they are about 0.35 s apart; twice that also covers a slower second tap, and a
    /// finger that was already on its way.
    static let strayTapWait: Double = 0.7
}

/// `withAnimation`, without the movement when the owner turned on Reduce Motion.
@MainActor
func withMotion(_ animation: Animation, _ change: () -> Void) {
    if UIAccessibility.isReduceMotionEnabled { change() } else { withAnimation(animation, change) }
}

/// Has VoiceOver read `text` when something changed that it would not read by itself. To its end:
/// often a button goes at the same moment, and VoiceOver would read where it lands instead.
@MainActor
func announce(_ text: String) {
    var words = AttributedString(text)
    words.accessibilitySpeechAnnouncementPriority = .high
    AccessibilityNotification.Announcement(words).post()
}

extension Color {
    /// A palette colour that turns to its stronger form while Increase Contrast is on.
    init(_ color: PaletteColor) {
        let normal = UIColor(hex: color.hex, alpha: color.opacity)
        let strong = UIColor(hex: color.strongHex, alpha: color.strongOpacity)
        self.init(uiColor: UIColor { $0.accessibilityContrast == .high ? strong : normal })
    }
}

private extension UIColor {
    /// 0xRRGGBB, sRGB.
    convenience init(hex: UInt32, alpha: Double) {
        self.init(
            red: CGFloat((hex >> 16) & 0xFF) / 255,
            green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255,
            alpha: CGFloat(alpha)
        )
    }
}
