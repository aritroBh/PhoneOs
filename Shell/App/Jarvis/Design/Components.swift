import SwiftUI
import JarvisKit

// Small building blocks shared by the screens. Tokens only (Theme, JarvisIcon).

/// A surface with the 1 px inner bezel. No shadow, gradient or blur.
struct Bezeled: ViewModifier {
    var fill: Color = Theme.surface
    var radius: CGFloat = Theme.radiusCard
    var stroke: Color = Theme.bezel

    func body(content: Content) -> some View {
        content
            .background(RoundedRectangle(cornerRadius: radius, style: .continuous).fill(fill))
            .overlay(
                RoundedRectangle(cornerRadius: radius, style: .continuous)
                    .strokeBorder(stroke, lineWidth: Theme.bezelWidth)
            )
    }
}

extension View {
    func card(fill: Color = Theme.surface, radius: CGFloat = Theme.radiusCard) -> some View {
        modifier(Bezeled(fill: fill, radius: radius))
    }

    /// The app's ground behind a screen.
    func screenBackground() -> some View {
        background(Theme.ground.ignoresSafeArea())
    }
}

/// An 8 pt status dot that pulses (1.4 s) while `pulsing`, unless Reduce Motion is on.
struct StatusDot: View {
    var color: Color
    var pulsing = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var dim = false

    var body: some View {
        Circle()
            .fill(color)
            .frame(width: Theme.dot, height: Theme.dot)
            .opacity(pulsing && dim ? 0.45 : 1)
            .scaleEffect(pulsing && dim ? 0.8 : 1)
            .onAppear { startPulse() }
            .onChange(of: pulsing) { _, _ in startPulse() }
            .accessibilityHidden(true)
    }

    private func startPulse() {
        // A picture of the gallery needs it at rest.
        guard pulsing, !reduceMotion, !LaunchOptions.current.gallery.isPictured else {
            dim = false
            return
        }
        withAnimation(.easeInOut(duration: Theme.pulsePeriod / 2).repeatForever(autoreverses: true)) {
            dim = true
        }
    }
}

/// Dot + text: status never relies on colour alone.
struct StatusPill: View {
    var status: LiveRun.Status

    var body: some View {
        HStack(spacing: 6) {
            StatusDot(color: status.color, pulsing: status.pulses)
            Text(status.title)
                .font(Theme.meta.weight(.semibold))
                .foregroundStyle(Theme.textPrimary)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .frame(minHeight: 28)
        .modifier(Bezeled(fill: Theme.raised, radius: Theme.radiusChip))
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("status.pill")
    }
}

extension LiveRun.Status {
    var color: Color {
        switch self {
        case .standingBy: Theme.textTertiary
        case .driving, .replaying: Theme.tally
        case .needsYou, .locked: Theme.warning
        case .done: Theme.connected
        case .stopped: Theme.error
        }
    }

    var pulses: Bool {
        switch self {
        case .driving, .replaying, .needsYou, .locked: true
        default: false
        }
    }
}

/// White primary button (52 pt or taller, radius 16). Grey while it cannot be used.
struct PrimaryButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        ButtonFace(configuration: configuration, text: Theme.primaryText, fill: Theme.primaryFill,
                   pressedFill: Theme.primaryFill.opacity(0.85), stroke: .clear)
    }
}

/// Graphite secondary button with a control bezel.
struct SecondaryButtonStyle: ButtonStyle {
    var foreground: Color = Theme.textPrimary

    func makeBody(configuration: Configuration) -> some View {
        ButtonFace(configuration: configuration, text: foreground, fill: Theme.secondaryFill,
                   pressedFill: Theme.secondaryFillPressed, stroke: Theme.controlBezel)
    }
}

/// What both button styles draw. The words may take several lines; a button that cannot be
/// used now is grey on grey, still readable.
private struct ButtonFace: View {
    var configuration: ButtonStyleConfiguration
    var text: Color
    var fill: Color
    var pressedFill: Color
    var stroke: Color
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        configuration.label
            .font(Theme.rowTitle)
            .multilineTextAlignment(.center)
            .foregroundStyle(isEnabled ? text : Theme.textTertiary)
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, minHeight: Theme.buttonHeight)
            .modifier(Bezeled(
                fill: !isEnabled ? Theme.raisedHigh : configuration.isPressed ? pressedFill : fill,
                radius: Theme.radiusButton,
                stroke: isEnabled ? stroke : Theme.bezel
            ))
            .contentShape(RoundedRectangle(cornerRadius: Theme.radiusButton, style: .continuous))
            .animation(Theme.fast, value: configuration.isPressed)
    }
}

/// For a control that starts or approves something and comes up where a finger may be on its way
/// to another one, or tapping it for the second time (Stop, above all): it can be used only a
/// moment after it appeared.
private struct StrayTapGuard: ViewModifier {
    @State private var ready = false

    func body(content: Content) -> some View {
        content
            .disabled(!ready)
            .task {
                try? await Task.sleep(for: .seconds(LaunchOptions.current.gallery.strayTapWait))
                withMotion(Theme.fast) { ready = true }
            }
    }
}

extension View {
    func strayTapGuard() -> some View { modifier(StrayTapGuard()) }
}

/// A round icon button that starts something ("Start task", "New skill"): white, 44 pt.
/// Grey while it cannot be used. Its name comes from `accessibilityLabel`.
struct RoundIconLabel: View {
    var icon: JarvisIcon
    var size: CGFloat = Theme.iconStandard
    /// White; otherwise a quiet grey one (the microphone).
    var filled = true
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        Image.decorative(icon, size: size)
            .foregroundStyle(!isEnabled ? Theme.textTertiary : filled ? Theme.primaryText : Theme.textSoft)
            .frame(width: Theme.minTarget, height: Theme.minTarget)
            .background(Circle().fill(isEnabled && filled ? Theme.primaryFill : Theme.raisedHigh))
            .contentShape(Circle())
    }
}

/// Side by side at ordinary text sizes; one under the other, from the left, at the
/// accessibility sizes, where two texts no longer fit beside each other.
struct AdaptiveStack<Content: View>: View {
    var alignment: VerticalAlignment = .center
    var spacing: CGFloat = Theme.gap
    @ViewBuilder var content: Content
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        if textSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: min(spacing, Theme.gapSmall)) { content }
        } else {
            HStack(alignment: alignment, spacing: spacing) { content }
        }
    }
}

/// A text and what belongs to it at the right edge (a value, a chip); under the text at the
/// accessibility sizes.
struct TextAndTrailing<Leading: View, Trailing: View>: View {
    var alignment: VerticalAlignment = .center
    @ViewBuilder var leading: Leading
    @ViewBuilder var trailing: Trailing

    var body: some View {
        AdaptiveStack(alignment: alignment, spacing: Theme.gapSmall) {
            leading.frame(maxWidth: .infinity, alignment: .leading)
            trailing
        }
    }
}

/// A bottom sheet's page: the content scrolls when it does not fit, the buttons under it stay
/// where they are. Half the screen high, all of it at the accessibility text sizes.
struct SheetPage<Content: View, Buttons: View>: View {
    var detents: Set<PresentationDetent> = [.medium, .large]
    @ViewBuilder var content: Content
    @ViewBuilder var buttons: Buttons
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        VStack(spacing: Theme.gap) {
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.gutter) { content }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 28)
                    .padding(.bottom, 4)
            }
            .scrollBounceBehavior(.basedOnSize)
            .scrollDismissesKeyboard(.immediately)
            buttons
        }
        .padding(.horizontal, 20)
        .padding(.bottom, 12)
        .presentationDetents(textSize.isAccessibilitySize ? [.large] : detents)
        .presentationDragIndicator(.visible)
        .presentationBackground(Theme.sheet)
        .presentationCornerRadius(Theme.radiusSheet)
    }
}

/// The box of a text field. All of it takes the tap, not only the line of text, and its edge
/// can be seen when the field is empty.
struct FieldBox: ViewModifier {
    var radius: CGFloat = Theme.radiusElement
    @FocusState private var focused: Bool

    func body(content: Content) -> some View {
        content
            .focused($focused)
            .foregroundStyle(Theme.textPrimary)
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, minHeight: Theme.minTarget)
            .modifier(Bezeled(fill: Theme.well, radius: radius, stroke: Theme.fieldBezel))
            .contentShape([.interaction, .accessibility], RoundedRectangle(cornerRadius: radius, style: .continuous))
            .onTapGesture { focused = true }
    }
}

extension View {
    /// A text field in its box (`FieldBox`).
    func fieldBox(radius: CGFloat = Theme.radiusElement) -> some View {
        modifier(FieldBox(radius: radius))
    }
}

/// A chip: icon (optional) + text on a tinted fill.
struct Chip: View {
    var text: String
    var icon: JarvisIcon?
    var foreground: Color = Theme.textPrimary
    var fill: Color = Theme.raised

    var body: some View {
        HStack(spacing: 6) {
            if let icon { Image.decorative(icon, size: Theme.iconCompact) }
            Text(text).font(Theme.meta.weight(.semibold))
        }
        .foregroundStyle(foreground)
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .frame(minHeight: 26)
        .modifier(Bezeled(fill: fill, radius: Theme.radiusChip))
        .accessibilityElement(children: .combine)
    }
}

/// A section label above a card ("Learned flows", "Always ask before"). No icon.
struct SectionLabel: View {
    var text: String

    var body: some View {
        Text(text)
            .font(Theme.sectionLabel)
            .foregroundStyle(Theme.textSecondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 4)
            .accessibilityAddTraits(.isHeader)
    }
}

/// A screen's large title with an optional subtitle.
struct ScreenTitle: View {
    var title: String
    var subtitle: String?
    /// The title's accessibility identifier (`<screen>.title`).
    var identifier: String

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title)
                .font(Theme.largeTitle)
                .tracking(Theme.largeTitleTracking)
                .foregroundStyle(Theme.textPrimary)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier(identifier)
            if let subtitle {
                Text(subtitle).font(Theme.body).foregroundStyle(Theme.textSecondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// The 32 pt status tile of an Activity row: icon + colour (the row's text carries the
/// status in words too).
struct StatusTile: View {
    var status: TaskRecord.Status

    private var style: (icon: JarvisIcon, color: Color, fill: Color) {
        switch status {
        case .success: (.check, Theme.connected, Theme.raisedHigh)
        case .cancelled: (.stop, Theme.textSecondary, Theme.raisedHigh)
        case .failed: (.error, Theme.errorText, Theme.errorFill)
        case .blocked: (.denied, Theme.errorText, Theme.errorFill)
        // Not an error: the phone stayed locked; running it again after an unlock is fine.
        case .interrupted: (.lock, Theme.textSoft, Theme.raisedHigh)
        }
    }

    var body: some View {
        Image.decorative(style.icon, size: Theme.iconStandard)
            .foregroundStyle(style.color)
            .frame(width: Theme.statusTile, height: Theme.statusTile)
            .modifier(Bezeled(fill: style.fill, radius: Theme.radiusElement))
    }
}

extension TaskRecord.Status {
    var title: String {
        switch self {
        case .success: "Done"
        case .failed: "Failed"
        case .cancelled: "Stopped"
        case .blocked: "Blocked"
        case .interrupted: "Phone stayed locked"
        }
    }
}

/// An honest "not yet" card: what the feature will do and what it waits for. No fake rows.
struct ComingCard: View {
    var icon: JarvisIcon
    var title: String
    var message: String
    var points: [String]
    var identifier: String

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            Image.decorative(icon, size: Theme.iconDisplay)
                .foregroundStyle(Theme.textSoft)
                .frame(width: Theme.heroTile, height: Theme.heroTile)
                .modifier(Bezeled(fill: Theme.raisedHigh, radius: Theme.radiusButton))
            Text(title)
                .font(Theme.rowTitle)
                .foregroundStyle(Theme.textPrimary)
                .accessibilityIdentifier("\(identifier).heading")
            Text(message)
                .font(Theme.body)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
            if !points.isEmpty {
                VStack(alignment: .leading, spacing: Theme.gapSmall) {
                    ForEach(points, id: \.self) { point in
                        HStack(alignment: .firstTextBaseline, spacing: Theme.gapSmall) {
                            Image.decorative(.hollowDot, size: Theme.iconCompact)
                                .foregroundStyle(Theme.textTertiary)
                            Text(point)
                                .font(Theme.meta)
                                .foregroundStyle(Theme.textSoft)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
                .padding(.top, 4)
            }
            Chip(text: "Needs the next core update", icon: .clock, foreground: Theme.textSoft, fill: Theme.raisedHigh)
                .padding(.top, 4)
        }
        .padding(20)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(identifier)
    }
}
