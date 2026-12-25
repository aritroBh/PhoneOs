import SwiftUI
import JarvisKit

/// For the content of a sheet that can be open while a run starts by itself: a schedule is due, a
/// paired device or Siri asks, "Hey Jarvis" is heard. iOS shows the run view only when the sheet
/// is gone. Until then a bar at the sheet's foot says that Jarvis works and stops it, and what
/// Jarvis asks comes up over the sheet; what the owner was typing stays. Not for a sheet that
/// closes by itself when a run starts (the setup's pages): a question over a sheet that is on its
/// way out would go with it, and the owner would have to open it again.
private struct RunBehindSheet: ViewModifier {
    @EnvironmentObject private var model: AppModel

    /// A run view waits for the sheet to go (also with the result of a run that is over).
    private var isWaiting: Bool { model.covers.shown != nil }

    func body(content: Content) -> some View {
        content
            .safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 0) {
                    if model.question.isAside { QuestionWaitsRow() }
                    if isWaiting { RunBar() }
                    if model.launch.gallery.remoteStarts, !model.remoteDevices.isEmpty, !isWaiting {
                        // UI tests: a paired device starts a task while the sheet is open.
                        Button("Test Mac starts a task") { model.seededDeviceStarts("Turn off Wi-Fi") }
                            .font(Theme.monoSmall)
                            .foregroundStyle(Theme.textSoft)
                            .frame(minHeight: Theme.minTarget)
                            .accessibilityIdentifier("qa.remoteStarts")
                    }
                }
            }
            .ownerPrompts(active: isWaiting)
    }
}

extension View {
    func runBehindSheet() -> some View { modifier(RunBehindSheet()) }
}

/// What Jarvis does behind the sheet, with Stop; then how it ended.
private struct RunBar: View {
    @EnvironmentObject private var model: AppModel

    private var bar: RunBarText {
        RunBarText(isRunning: model.isRunning, startsSoon: model.startsAt != nil, live: model.live, workflow: model.covers.shown == .workflow ? model.workflowProgress : nil)
    }

    var body: some View {
        AdaptiveStack {
            HStack(alignment: .firstTextBaseline, spacing: Theme.gapSmall) {
                StatusDot(color: bar.status.color, pulsing: bar.status.pulses)
                VStack(alignment: .leading, spacing: 2) {
                    Text(bar.title).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                    Text(bar.detail).font(Theme.meta).foregroundStyle(Theme.textSecondary).lineLimit(2)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("run.bar")
            if model.isRunning {
                Button("Stop") { model.stop() }
                    .buttonStyle(SecondaryButtonStyle())
                    .frame(maxWidth: Theme.barButtonWidth)
                    .accessibilityIdentifier("run.bar.stop")
            }
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, Theme.gapSmall)
        .background(Theme.raised)
        .overlay(alignment: .top) { Rectangle().fill(Theme.controlBezel).frame(height: Theme.bezelWidth) }
        .onAppear { announce(bar.title) }
        .onChange(of: bar.title) { _, title in announce(title) }
    }
}
