import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

/// A run on the lock screen and in the Dynamic Island. Every word here is fixed; the state
/// brings numbers and, with the owner's setting, the name of the app Jarvis works in.
struct RunLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: JarvisActivityAttributes.self) { context in
            LockScreenView(look: RunLook(context), run: context.attributes.run)
                .activityBackgroundTint(Theme.ground)
                .activitySystemActionForegroundColor(Theme.textPrimary)
        } dynamicIsland: { context in
            let look = RunLook(context)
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
                    // Beside the tile, as on the lock screen: iOS centres what is narrower.
                    StateText(look: look)
                        .frame(maxWidth: .infinity, alignment: .leading)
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
    /// Set when nothing is known of the present: the start of the run, from which iOS counts.
    var onlySince: Date?

    init(_ context: ActivityViewContext<JarvisActivityAttributes>) {
        let state = context.state
        step = state.step
        canStop = true
        let steps = state.step > 0 && state.maxSteps > 0 ? "Step \(state.step) of at most \(state.maxSteps)" : nil
        detail = [state.appName, steps].compactMap { $0 }.joined(separator: " · ")
        switch state.phase {
        case .working:
            (icon, color, title) = (.ask, Theme.tally, "Working")
        case .resting:
            // The model on the phone has used the processor as long as iOS allows for now.
            (icon, color, title) = (.ask, Theme.tally, "Pausing, goes on by itself")
        case .cooling:
            (icon, color, title) = (.ask, Theme.warning, "Slower: the iPhone is hot")
        case .needsOK:
            (icon, color, title) = (.guardrail, Theme.warning, "Waiting for your OK")
        case .needsUnlock:
            (icon, color, title) = (.lock, Theme.warning, "Waiting for an unlock")
        case .needsYou:
            (icon, color, title) = (.guardrail, Theme.warning, "Waiting for you")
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
        case .working, .resting, .cooling, .needsOK, .needsUnlock, .needsYou:
            // Jarvis's last word is some seconds old, so it may not be true any more: iOS does
            // not take its updates while another app is in front, or Jarvis was suspended or
            // closed. When the task began stays true whatever happened. (A question and an
            // interruption reach the owner as notifications.)
            if context.isStale {
                (icon, color, title) = (.ask, Theme.textSoft, "Task started")
                onlySince = context.attributes.startedAt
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
            if let since = look.onlySince {
                Text("\(since, style: .relative) ago. Open Jarvis to see more.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
            } else if let detail = look.detail {
                Text(detail)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .contentTransition(.numericText())
            }
        }
        .lineLimit(2)
        .minimumScaleFactor(0.8)
        .accessibilityElement(children: .combine)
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
// there, and iOS puts these views into it also when they are hidden from accessibility (iOS 26.5).
// They change with every step, so what an approval given on the home screen is bound to leaves the
// island out while it is small (docs/ARCHITECTURE.md, *Background running and Live Activity*).
// The words below are therefore VoiceOver's: the state and the step, no more than on the lock
// screen. The views keep one size, so the island does not twitch while the step counts on.
//
// The phone test asks whether an update arrives here, and the runner reads its number.

private struct IslandMark: View {
    var look: RunLook

    var body: some View {
        Image.decorative(look.icon, size: Theme.iconStandard)
            .foregroundStyle(look.color)
            .frame(width: Theme.iconDisplay, height: Theme.iconDisplay)
            // The island does not grow with the text size, so neither does what is in it.
            .dynamicTypeSize(.large)
            .accessibilityElement()
            .accessibilityLabel(look.title)
    }
}

private struct IslandStep: View {
    /// Room for three digits (a task may take 500 steps) and for the clock up to 59:59, which
    /// is drawn smaller after that.
    private static let width: CGFloat = 34

    var look: RunLook
    var isPhoneTest: Bool

    /// The clock says by itself what it is; the step is a number, and a dot before the first one.
    @ViewBuilder private var text: some View {
        if isPhoneTest {
            // `PhoneTestRunner.activityText`.
            Text("\(look.step)").accessibilityLabel("Test \(look.step)")
        } else if let since = look.onlySince {
            Text(since, style: .timer)
        } else if look.step > 0 {
            Text("\(look.step)").accessibilityLabel("Step \(look.step)")
        } else {
            Text("·").accessibilityHidden(true)
        }
    }

    var body: some View {
        text
            .font(Theme.mono.weight(.semibold))
            .foregroundStyle(look.color)
            .multilineTextAlignment(.center)
            .lineLimit(1)
            .minimumScaleFactor(0.7)
            .frame(width: Self.width, height: Theme.iconDisplay)
            .dynamicTypeSize(.large)
    }
}
