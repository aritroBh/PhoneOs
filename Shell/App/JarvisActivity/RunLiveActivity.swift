import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

/// A run on the lock screen and in the Dynamic Island. Every word here is fixed; the state
/// brings numbers and, with the owner's setting, the name of the app Jarvis works in.
struct RunLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: JarvisActivityAttributes.self) { context in
            LockScreenView(look: RunLook(context.state, isStale: context.isStale), run: context.attributes.run)
                .activityBackgroundTint(Theme.ground)
                .activitySystemActionForegroundColor(Theme.textPrimary)
        } dynamicIsland: { context in
            let look = RunLook(context.state, isStale: context.isStale)
            return DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    StateTile(look: look)
                        .padding(.leading, 4)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    if look.canStop {
                        StopButton(run: context.attributes.run)
                    }
                }
                DynamicIslandExpandedRegion(.center) {
                    StateText(look: look)
                }
            } compactLeading: {
                IslandMark(look: look)
            } compactTrailing: {
                IslandStep(look: look, isPhoneTest: context.attributes.isPhoneTest)
            } minimal: {
                IslandMark(look: look)
            }
            .keylineTint(look.color)
        }
    }
}

/// A state in icon, colour and words.
struct RunLook {
    var icon: JarvisIcon
    var color: Color
    var title: String
    var detail: String?
    /// The step alone, for the island.
    var step: Int
    var canStop: Bool

    init(_ state: JarvisActivityAttributes.ContentState, isStale: Bool) {
        step = state.step
        canStop = true
        let steps = state.step > 0 && state.maxSteps > 0 ? "Step \(state.step) of at most \(state.maxSteps)" : nil
        detail = [state.appName, steps].compactMap { $0 }.joined(separator: " · ")
        switch state.phase {
        case .working:
            (icon, color, title) = (.ask, Theme.tally, "Working")
        case .needsOK:
            (icon, color, title) = (.guardrail, Theme.warning, "Waiting for your OK")
        case .needsUnlock:
            (icon, color, title) = (.lock, Theme.warning, "Waiting for an unlock")
        case .done:
            (icon, color, title) = (.success, Theme.connected, "Done")
        case .stopped:
            (icon, color, title) = (.stop, Theme.textSecondary, "Stopped")
        case .failed:
            (icon, color, title) = (.error, Theme.errorText, "Failed")
        }
        switch state.phase {
        case .done, .stopped, .failed:
            canStop = false
        case .working, .needsOK, .needsUnlock:
            // Nothing was heard for a while, so what Jarvis did last may not be what it does
            // now. Why is not known here: it was suspended or closed, or iOS did not take its
            // updates while another app was in front. (That it was interrupted, a notification
            // says, `KeepAlive`.)
            if isStale {
                (icon, color, title) = (.hollowDot, Theme.textSecondary, "No news for a while")
                detail = "Open Jarvis to see."
            }
        }
        if detail?.isEmpty == true { detail = nil }
    }
}

private struct LockScreenView: View {
    var look: RunLook
    var run: String

    var body: some View {
        HStack(spacing: Theme.gap) {
            StateTile(look: look)
            StateText(look: look)
            Spacer(minLength: Theme.gapSmall)
            if look.canStop {
                StopButton(run: run)
            }
        }
        .padding(Theme.gutter)
        // iOS gives the lock screen's activity 160 points of height at most and cuts what is
        // taller: the text grows with the owner's setting as far as that allows.
        .dynamicTypeSize(...DynamicTypeSize.accessibility2)
    }
}

/// The state's icon on a graphite tile, as in the app's rows.
private struct StateTile: View {
    var look: RunLook

    var body: some View {
        Image.decorative(look.icon, size: Theme.iconProminent)
            .foregroundStyle(look.color)
            .frame(width: Theme.skillTile, height: Theme.skillTile)
            .background(RoundedRectangle(cornerRadius: Theme.radiusElement, style: .continuous).fill(Theme.raisedHigh))
            .overlay(
                RoundedRectangle(cornerRadius: Theme.radiusElement, style: .continuous)
                    .strokeBorder(Theme.bezel, lineWidth: Theme.bezelWidth)
            )
    }
}

private struct StateText: View {
    var look: RunLook

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(look.title)
                .font(Theme.rowTitle)
                .foregroundStyle(Theme.textPrimary)
            if let detail = look.detail {
                Text(detail)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .contentTransition(.numericText())
            }
        }
        .lineLimit(2)
        .minimumScaleFactor(0.8)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(["Jarvis", look.title, look.detail].compactMap { $0 }.joined(separator: ", "))
    }
}

private struct StopButton: View {
    var run: String

    var body: some View {
        Button(intent: StopRunIntent(run: run)) {
            Label {
                Text("Stop")
            } icon: {
                Image.decorative(.stop, size: Theme.iconCompact)
            }
            .font(Theme.rowTitle)
            .foregroundStyle(Theme.textPrimary)
            .padding(.horizontal, 14)
            .frame(minHeight: Theme.minTarget)
            .background(Capsule().fill(Theme.secondaryFill))
            .overlay(Capsule().strokeBorder(Theme.controlBezel, lineWidth: Theme.bezelWidth))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Stop Jarvis")
    }
}

// The small island is part of the home screen's accessibility tree, which is what Jarvis reads
// there. An approval given on the home screen holds only while that tree stays exactly the
// same (docs/ARCHITECTURE.md, *approval path*), and the step counts on between the question
// and the look after it. So these two views never change what is in the tree: a fixed size,
// and nothing for accessibility to read. VoiceOver reads the state on the lock screen and in
// the expanded island.
//
// One exception: the phone test asks whether an update arrives here, and the runner has to read
// the number for that. No task runs then, and no approval depends on the home screen.

private struct IslandMark: View {
    var look: RunLook

    var body: some View {
        Image.decorative(look.icon, size: Theme.iconStandard)
            .foregroundStyle(look.color)
            .frame(width: Theme.iconDisplay, height: Theme.iconDisplay)
            // The island does not grow with the text size, so neither does what is in it.
            .dynamicTypeSize(.large)
            .accessibilityHidden(true)
    }
}

private struct IslandStep: View {
    /// Room for three digits (a task may take 500 steps).
    private static let width: CGFloat = 34

    var look: RunLook
    var isPhoneTest: Bool

    var body: some View {
        Text(look.step > 0 ? "\(look.step)" : "·")
            .font(Theme.mono.weight(.semibold))
            .foregroundStyle(look.color)
            .lineLimit(1)
            .minimumScaleFactor(0.7)
            .frame(width: Self.width, height: Theme.iconDisplay)
            .dynamicTypeSize(.large)
            .accessibilityHidden(!isPhoneTest)
            // `PhoneTestRunner.activityText`.
            .accessibilityLabel("Test \(look.step)")
    }
}
