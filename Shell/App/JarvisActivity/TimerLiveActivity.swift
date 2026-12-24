import ActivityKit
import AlarmKit
import AppIntents
import SwiftUI
import WidgetKit

/// The countdown of a timer Jarvis set, on the lock screen and in the Dynamic Island. Every word
/// is fixed: what the timer is for, iOS shows when it rings, on a screen of its own.
struct TimerLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: AlarmAttributes<JarvisTimer>.self) { context in
            HStack(spacing: Theme.gap) {
                TimerTile()
                TimerText(mode: context.state.mode)
                Spacer(minLength: Theme.gapSmall)
                CancelButton(timer: context.state.alarmID)
            }
            .padding(Theme.gutter)
            // The height iOS gives an activity on the lock screen ends (`RunLiveActivity`).
            .dynamicTypeSize(...DynamicTypeSize.accessibility2)
            .activityBackgroundTint(Theme.ground)
            .activitySystemActionForegroundColor(Theme.textPrimary)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    TimerTile().padding(.leading, 4)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    CancelButton(timer: context.state.alarmID)
                }
                DynamicIslandExpandedRegion(.center) {
                    TimerText(mode: context.state.mode)
                }
            } compactLeading: {
                IslandIcon()
            } compactTrailing: {
                IslandTime(mode: context.state.mode)
            } minimal: {
                IslandIcon()
            }
            .keylineTint(Theme.warning)
        }
    }
}

private extension AlarmPresentationState.Mode {
    /// The time that runs, `nil` when none does (iOS shows the ringing itself, and Jarvis offers
    /// no pause).
    var runs: ClosedRange<Date>? {
        guard case .countdown(let countdown) = self, countdown.startDate < countdown.fireDate else { return nil }
        return countdown.startDate...countdown.fireDate
    }
}

private struct TimerTile: View {
    var body: some View {
        Image.decorative(.alarm, size: Theme.iconProminent)
            .foregroundStyle(Theme.warning)
            .frame(width: Theme.skillTile, height: Theme.skillTile)
            .background(RoundedRectangle(cornerRadius: Theme.radiusElement, style: .continuous).fill(Theme.raisedHigh))
            .overlay(
                RoundedRectangle(cornerRadius: Theme.radiusElement, style: .continuous)
                    .strokeBorder(Theme.bezel, lineWidth: Theme.bezelWidth)
            )
    }
}

private struct TimerText: View {
    var mode: AlarmPresentationState.Mode

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if let runs = mode.runs {
                Text(timerInterval: runs, countsDown: true)
                    .font(Theme.question)
                    .monospacedDigit()
                    .foregroundStyle(Theme.textPrimary)
            } else {
                Text("Time is up").font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
            }
            Text("Jarvis timer").font(Theme.meta).foregroundStyle(Theme.textSecondary)
        }
        .lineLimit(1)
        .minimumScaleFactor(0.8)
        .accessibilityElement(children: .combine)
    }
}

private struct CancelButton: View {
    var timer: UUID

    var body: some View {
        Button(intent: CancelTimerIntent(timer: timer)) {
            Text("Cancel")
                .font(Theme.rowTitle)
                .foregroundStyle(Theme.textPrimary)
                .padding(.horizontal, 14)
                .frame(minHeight: Theme.minTarget)
                .background(Capsule().fill(Theme.secondaryFill))
                .overlay(Capsule().strokeBorder(Theme.controlBezel, lineWidth: Theme.bezelWidth))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Cancel the timer")
    }
}

// The small island is part of the home screen as Jarvis reads it, and an approval given there
// holds only while that stays the same (`RunLiveActivity`): a fixed size, and nothing to read.

private struct IslandIcon: View {
    var body: some View {
        Image.decorative(.alarm, size: Theme.iconStandard)
            .foregroundStyle(Theme.warning)
            .frame(width: Theme.iconDisplay, height: Theme.iconDisplay)
            .dynamicTypeSize(.large)
            .accessibilityHidden(true)
    }
}

private struct IslandTime: View {
    /// Room for "1:59:59".
    private static let width: CGFloat = 56

    var mode: AlarmPresentationState.Mode

    var body: some View {
        Group {
            if let runs = mode.runs { Text(timerInterval: runs, countsDown: true) } else { Text("0:00") }
        }
        .font(Theme.mono.weight(.semibold))
        .foregroundStyle(Theme.warning)
        .lineLimit(1)
        .minimumScaleFactor(0.7)
        .multilineTextAlignment(.trailing)
        .frame(width: Self.width, height: Theme.iconDisplay)
        .dynamicTypeSize(.large)
        .accessibilityHidden(true)
    }
}
