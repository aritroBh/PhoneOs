import SwiftUI
import JarvisKit

/// Phone test, from Control: what it does, what can be ticked, Start, and the last report. While
/// it runs, `PhoneTestRunView` is over everything.
struct PhoneTestView: View {
    @EnvironmentObject private var model: AppModel
    @State private var ticked: Set<String> = []

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "Phone test",
                            subtitle: "Measures what only this iPhone can tell: how fast it is, how long iOS lets Jarvis work, and how well the runner reads and taps.",
                            identifier: "phoneTest.title")
                steps
                choices
                start
                if let record = model.phoneTestState.record, record.finishedAt != nil {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionLabel(text: "Last test")
                        PhoneTestReportCard()
                    }
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
    }

    /// What the owner has to do.
    private var steps: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "What you do")
            VStack(alignment: .leading, spacing: Theme.gap) {
                numbered(1, "Unplug the iPhone. It should be at least 40 % full.")
                numbered(2, "Start the runner by its icon when Jarvis asks for it, and lock the iPhone once. Both come in the first five minutes.")
                numbered(3, "Leave the iPhone alone for about twelve minutes. It opens Settings, Safari and the Home Screen by itself.")
                numbered(4, "Read the report and share it.")
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
            if !model.phoneTestHasModel {
                note("There is no model on this iPhone yet. With one (Control, On-device model) the test also says how fast Jarvis thinks here. It works without.")
                    .accessibilityIdentifier("phoneTest.noModel")
            }
            note("The test touches only the search field of Settings, a page of its own and an empty page in Safari. It opens no messages, photos or accounts. The report has numbers, times and versions in it, and nothing that was on your screen.")
                .accessibilityIdentifier("phoneTest.promise")
        }
    }

    private func note(_ text: String) -> some View {
        Text(text)
            .font(Theme.meta)
            .foregroundStyle(Theme.textSecondary)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 4)
    }

    private func numbered(_ number: Int, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Theme.gapSmall) {
            Text("\(number).").font(Theme.mono).foregroundStyle(Theme.textTertiary)
            Text(text).font(Theme.body).foregroundStyle(Theme.textPrimary).fixedSize(horizontal: false, vertical: true)
        }
        .accessibilityElement(children: .combine)
    }

    /// The parts that may end Jarvis, off unless the owner ticks them.
    private var choices: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Only if you like")
            VStack(spacing: 0) {
                ForEach(Array(PhoneTestStepID.choices.enumerated()), id: \.element.id) { index, choice in
                    if index > 0 { Divider().overlay(Theme.bezel).padding(.leading, Theme.gutter) }
                    Toggle(isOn: Binding(
                        get: { ticked.contains(choice.id) },
                        set: { if $0 { ticked.insert(choice.id) } else { ticked.remove(choice.id) } }
                    )) {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(choice.title).font(Theme.body).foregroundStyle(Theme.textPrimary)
                            Text(choice.warning)
                                .font(Theme.meta)
                                .foregroundStyle(Theme.textSecondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .tint(Theme.connected)
                    .padding(.horizontal, Theme.gutter)
                    .padding(.vertical, 12)
                    .accessibilityIdentifier("phoneTest.choice.\(choice.id)")
                }
            }
            .card()
        }
    }

    @ViewBuilder private var start: some View {
        VStack(alignment: .leading, spacing: 10) {
            Button("Start") { model.startPhoneTest(ticked: ticked) }
                .buttonStyle(PrimaryButtonStyle())
                .disabled(model.phoneTestObstacle != nil)
                .accessibilityIdentifier("phoneTest.start")
            if let obstacle = model.phoneTestObstacle { InlineError(text: obstacle, identifier: "phoneTest.obstacle") }
        }
    }
}

/// The report: read here, then shared from here. Nothing is sent by itself.
struct PhoneTestReportCard: View {
    @EnvironmentObject private var model: AppModel
    @State private var showsAll = false

    var body: some View {
        // Made from the record, which has nothing in it that was on a screen.
        if let report = model.phoneTestReport {
            VStack(alignment: .leading, spacing: Theme.gap) {
                Text(showsAll ? report : Self.beginning(of: report))
                    .font(Theme.monoSmall)
                    .foregroundStyle(Theme.textSoft)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(Theme.gap)
                    .card(fill: Theme.well, radius: Theme.radiusElement)
                    .accessibilityIdentifier("phoneTest.report")
                Button(showsAll ? "Show less" : "Show the whole report") { showsAll.toggle() }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("phoneTest.report.all")
                ShareLink(item: report, subject: Text("Jarvis phone test")) { Text("Share the report") }
                    .buttonStyle(PrimaryButtonStyle())
                    .accessibilityIdentifier("phoneTest.share")
                Text("You choose who gets it. On a Mac with this iPhone connected, Shell/scripts/phone-test-report.sh fetches it too.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    /// The first two dozen lines: enough to see what kind of text it is.
    private static func beginning(of report: String) -> String {
        report.split(separator: "\n", omittingEmptySubsequences: false).prefix(24).joined(separator: "\n") + "\n…"
    }
}

/// The test's own screen, over the whole app: what the owner has to do, how far it is, the page
/// the runner touches, and at the end the report.
struct PhoneTestRunView: View {
    @EnvironmentObject private var model: AppModel

    private var state: PhoneTestState { model.phoneTestState }

    var body: some View {
        ZStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 24) { page }
                    .padding(.horizontal, 20)
                    .padding(.vertical, 24)
            }
            .screenBackground()
            if state.pad != .hidden { PhoneTestPadView(pad: model.phoneTest.pad, mode: state.pad, emptied: state.emptied) }
        }
        .modifier(PhoneTestAlert(pad: model.phoneTest.pad, alert: state.alert))
    }

    @ViewBuilder private var page: some View {
        switch state.phase {
        case .waiting(let instruction): waiting(instruction)
        case .running: running
        case .cutOff: cutOff
        case .idle: result
        }
        if let problem = state.problem { InlineError(text: problem, identifier: "phoneTest.problem") }
    }

    /// One thing for the owner to do, large, with a way around it.
    @ViewBuilder private func waiting(_ instruction: PhoneTestInstruction) -> some View {
        ScreenTitle(title: instruction.title, subtitle: nil, identifier: "phoneTest.instruction.title")
        Text(instruction.text)
            .font(Theme.body)
            .foregroundStyle(Theme.textPrimary)
            .fixedSize(horizontal: false, vertical: true)
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card(fill: Theme.warningFill)
            .accessibilityIdentifier("phoneTest.instruction")
        if let leaveOut = instruction.leaveOut {
            Button(leaveOut) { model.phoneTest.leaveOut() }
                .buttonStyle(SecondaryButtonStyle())
                .accessibilityIdentifier("phoneTest.leaveOut")
        }
        progress
        stop
    }

    @ViewBuilder private var running: some View {
        ScreenTitle(title: "Leave the iPhone alone", subtitle: "The test opens other apps by itself. It is done when the report is here.",
                    identifier: "phoneTest.running.title")
        progress
        stop
    }

    @ViewBuilder private var cutOff: some View {
        ScreenTitle(title: "The test was cut off", subtitle: "What it has measured is kept. It can go on with the next step.",
                    identifier: "phoneTest.cutOff.title")
        Button("Go on") { model.phoneTest.goOn() }
            .buttonStyle(PrimaryButtonStyle())
            .accessibilityIdentifier("phoneTest.goOn")
        Button("End it here") { model.phoneTest.stop() }
            .buttonStyle(SecondaryButtonStyle())
            .accessibilityIdentifier("phoneTest.end")
        progress
    }

    @ViewBuilder private var result: some View {
        ScreenTitle(title: "The test is done", subtitle: "Read the report, then share it with whoever builds Jarvis for you.", identifier: "phoneTest.done.title")
        PhoneTestReportCard()
        Button("Close") { model.closePhoneTestResult() }
            .buttonStyle(SecondaryButtonStyle())
            .accessibilityIdentifier("phoneTest.close")
    }

    private var stop: some View {
        Button("Stop the test") { model.phoneTest.stop() }
            .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
            .accessibilityIdentifier("phoneTest.stop")
    }

    // MARK: How far it is

    private var progress: some View {
        let steps = state.record?.steps ?? []
        let over = steps.filter(\.state.isOver).count
        return VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: "Step \(min(over + 1, max(steps.count, 1))) of \(steps.count)")
            VStack(spacing: 0) {
                ForEach(Array(steps.enumerated()), id: \.element.id) { index, step in
                    if index > 0 { Divider().overlay(Theme.bezel).padding(.leading, Theme.gutter) }
                    row(step)
                }
            }
            .card()
            .accessibilityIdentifier("phoneTest.steps")
        }
    }

    private func row(_ step: PhoneTestRecord.Step) -> some View {
        TextAndTrailing {
            HStack(spacing: Theme.gapSmall) {
                Image.decorative(icon(step.state), size: Theme.iconCompact).foregroundStyle(color(step.state))
                Text(step.id.title).font(Theme.body).foregroundStyle(step.state == .waiting ? Theme.textTertiary : Theme.textPrimary)
            }
        } trailing: {
            Text(words(step)).font(Theme.meta).foregroundStyle(Theme.textSecondary)
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, 8)
        .accessibilityElement(children: .combine)
    }

    private func icon(_ state: PhoneTestRecord.Step.State) -> JarvisIcon {
        switch state {
        case .waiting: .hollowDot
        case .running: .play
        case .done: .success
        case .failed: .warning
        case .skipped: .remove
        case .ended: .error
        }
    }

    private func color(_ state: PhoneTestRecord.Step.State) -> Color {
        switch state {
        case .waiting, .skipped: Theme.textTertiary
        case .running: Theme.tally
        case .done: Theme.connected
        case .failed, .ended: Theme.warning
        }
    }

    private func words(_ step: PhoneTestRecord.Step) -> String {
        switch step.state {
        case .waiting: ""
        case .running: "now"
        case .done: "measured"
        case .failed: "not measured"
        case .skipped: "left out"
        case .ended: "iOS closed Jarvis"
        }
    }
}
