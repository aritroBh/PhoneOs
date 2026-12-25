import SwiftUI
import JarvisKit

/// Ask (running / done): what Jarvis sees (the Live view of the screen with its cursor, or
/// the element list), the step timeline, Stop; then the result. After the run the Live view
/// stays as a replay of it.
struct RunView: View {
    @EnvironmentObject private var model: AppModel

    private var live: LiveRun { model.live }

    var body: some View {
        VStack(spacing: Theme.gutter) {
            HStack {
                StatusPill(status: live.status, ended: live.result.map { TaskRecord.Status($0.outcome.status) },
                           isStarting: live.isStarting || model.startsAt != nil)
                Spacer(minLength: 0)
            }
            // The task's words scroll with the rest: a long task must not push everything else
            // off the screen.
            ScrollView {
                VStack(spacing: Theme.gutter) {
                    heading
                    if let at = model.startsAt { StartsSoon(at: at) }
                    OwnerWait(live: live)
                    if let result = live.result {
                        ResultCard(result: result, canChangeWords: live.canChangeWords, offer: model.modelOffer(after: live))
                    }
                    NextRequests(takesMore: true)
                    AnswersBefore()
                    // A task that never got to a step has nothing to look at or to play again.
                    if live.result == nil || !live.steps.isEmpty { TaskSight() }
                }
                .padding(.bottom, Theme.edgeFade)
            }
            .fadesAtEnd()

            BackgroundQALine(place: "run")
            controls
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.top, 20)
        .padding(.bottom, 12)
        .screenBackground(underBars: false)
        .questionWaits()
        .ownerPrompts(active: model.showingRun)
        // The model screen, for the offer on the result.
        .setupPages(active: model.showingRun && live.result != nil)
    }

    /// Where Jarvis is, the task in the owner's words, and what it runs under.
    private var heading: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(live.caption(appName: model.name(ofApp:)))
                .font(Theme.monoSmall.weight(.medium))
                .tracking(0.6)
                .foregroundStyle(Theme.textTertiary)
                .accessibilityIdentifier("run.caption")
            Text(live.task)
                .font(Theme.runTitle)
                .tracking(Theme.runTitleTracking)
                .foregroundStyle(Theme.textPrimary)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("run.title")
            if let skill = live.skillName {
                note("Using skill: \(skill)", icon: .skills, identifier: "run.skill")
            }
            // Not the owner's words: heard without a touch, or asked for by a paired device.
            if live.heardByVoice {
                note("Heard by voice", icon: .microphone, identifier: "run.heardByVoice")
            }
            if let device = live.requestedBy {
                note("From \(device)", icon: .remote, identifier: "run.requestedBy")
            }
            // Not before it begins, or while it waits for the owner's touch or for the unlock.
            if model.isRunning, model.startsAt == nil, live.status != .needsYou, live.status != .locked {
                note("Leave the screen alone while Jarvis works", icon: .info, identifier: "run.handsOff")
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 4)
    }

    private func note(_ text: String, icon: JarvisIcon, identifier: String) -> some View {
        Label {
            Text(text)
        } icon: {
            Image.decorative(icon, size: Theme.iconCompact)
        }
        .font(Theme.meta.weight(.semibold))
        .foregroundStyle(Theme.textSoft)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(text)
        .accessibilityIdentifier(identifier)
    }

    @ViewBuilder private var controls: some View {
        switch live.controls(isBusy: model.isRunning) {
        case .stop:
            Button {
                model.stop()
            } label: {
                Label {
                    Text("Stop")
                } icon: {
                    Image.decorative(.stop, size: Theme.iconStandard)
                }
            }
            .buttonStyle(SecondaryButtonStyle())
            .accessibilityIdentifier("run.stop")
        case .leave(let runAgain):
            VStack(alignment: .leading, spacing: Theme.gapSmall) {
                if let mark = live.runAgainMark {
                    Text(mark)
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSoft)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityIdentifier("run.runAgain.mark")
                }
                AdaptiveStack {
                    Button("New task") { model.dismissRun() }
                        .buttonStyle(SecondaryButtonStyle())
                        .accessibilityIdentifier("run.newTask")
                    if runAgain {
                        Button("Run again") { model.runAgain(live.task, skill: model.lastSkill) }
                            .buttonStyle(PrimaryButtonStyle())
                            .accessibilityIdentifier("run.runAgain")
                    }
                }
                // They stand where Stop was.
                .strayTapGuard()
            }
        }
    }
}

/// What a task sees and what it did: the Live view (after the task its replay) or the list of what
/// is on the screen, then the steps. On a task's page and on a workflow's, for the step that is a
/// task.
struct TaskSight: View {
    @EnvironmentObject private var model: AppModel
    /// Prefix of the accessibility identifiers: both pages can be in the tree at once.
    var prefix = "run"
    @State private var mode: SightMode = .screen

    var body: some View {
        let live = model.live
        VStack(spacing: Theme.gutter) {
            SightSwitch(mode: $mode, prefix: prefix)
            switch mode {
            case .screen:
                LiveScreenView(viewer: model.viewer, timeline: model.viewerTimeline, frames: model.viewerFrames,
                               holdStill: model.prompt != nil, isOver: live.result != nil, identifierPrefix: "\(prefix).live")
            case .elements:
                SightCard(live: live)
            }
            StepTimeline(steps: live.shownSteps(captions: model.viewerTimeline.steps.map(\.caption)))
        }
    }
}

/// What the sight area shows: the Live view or the list of what is on the screen.
enum SightMode: String, CaseIterable, Identifiable {
    case screen
    case elements

    var id: String { rawValue }

    var title: String {
        switch self {
        case .screen: "Screen"
        case .elements: "List"
        }
    }

    var icon: JarvisIcon {
        switch self {
        case .screen: .runner
        case .elements: .log
        }
    }
}

/// "Screen / List": a two-way switch, white when selected (like "How careful").
private struct SightSwitch: View {
    @Binding var mode: SightMode
    var prefix: String

    var body: some View {
        AdaptiveStack(spacing: 2) {
            ForEach(SightMode.allCases) { option in
                let selected = mode == option
                Button {
                    withMotion(Theme.fast) { mode = option }
                } label: {
                    Label {
                        Text(option.title)
                    } icon: {
                        Image.decorative(option.icon, size: Theme.iconCompact)
                    }
                    .font(Theme.meta.weight(.semibold))
                    .foregroundStyle(selected ? Theme.primaryText : Theme.textSecondary)
                    .frame(maxWidth: .infinity, minHeight: Theme.minTarget)
                    .background(
                        RoundedRectangle(cornerRadius: Theme.radiusElement - 2, style: .continuous)
                            .fill(selected ? Theme.primaryFill : Color.clear)
                    )
                    .contentShape(RoundedRectangle(cornerRadius: Theme.radiusElement - 2, style: .continuous))
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(selected ? .isSelected : [])
                .accessibilityIdentifier("\(prefix).view.\(option.rawValue)")
            }
        }
        .padding(3)
        .card(radius: Theme.radiusElement + 1)
    }
}

/// A run nobody touched the phone for is about to take it: how long the owner has to press Stop,
/// which is at the foot of the page. On a task's page and on a workflow's.
struct StartsSoon: View {
    /// iOS counts down by itself.
    var at: Date
    private static let words = "Nobody touched it for this. Tap Stop if you need it now."

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            HStack(alignment: .firstTextBaseline, spacing: Theme.gapSmall) {
                Image.decorative(.clock, size: Theme.iconProminent)
                    .foregroundStyle(Theme.tally)
                Text("Jarvis uses the iPhone in \(Text(timerInterval: at.addingTimeInterval(-60)...at, countsDown: true))")
                    .font(Theme.rowTitle)
                    .foregroundStyle(Theme.textPrimary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("run.startsSoon")
            }
            Text(Self.words)
                .font(Theme.body)
                .foregroundStyle(Theme.textSoft)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .onAppear { announce("Jarvis is about to use the iPhone. \(Self.words)") }
    }
}

/// What the run waits for that only the owner can do ("Unlock to continue", Face ID in an app), if
/// anything. On a task's page and on a workflow's.
struct OwnerWait: View {
    var live: LiveRun

    var body: some View {
        if live.status == .locked {
            WaitCard(id: "run.lock", icon: .lock, title: "Unlock to continue",
                     reason: live.lockReason
                         ?? "The phone is locked. Jarvis never enters a passcode; unlock it and the task goes on.",
                     waitedMs: live.lockedWaitMs)
        } else if let reason = live.ownerReason {
            WaitCard(id: "run.owner", icon: .guardrail, title: "Needs you", reason: reason, waitedMs: live.ownerWaitMs)
        }
    }
}

/// One such wait: the needs-you treatment, a symbol, the time waited.
private struct WaitCard: View {
    /// Prefix of the accessibility identifiers.
    var id: String
    var icon: JarvisIcon
    var title: String
    var reason: String
    var waitedMs: UInt64

    private var waited: String {
        let seconds = Int(waitedMs / 1_000)
        return "Waiting \(seconds / 60):" + String(format: "%02d", seconds % 60)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            HStack(spacing: Theme.gapSmall) {
                Image.decorative(icon, size: Theme.iconProminent)
                    .foregroundStyle(Theme.warning)
                Text(title)
                    .font(Theme.rowTitle)
                    .foregroundStyle(Theme.textPrimary)
                    .accessibilityIdentifier("\(id).title")
                Spacer()
                StatusDot(color: Theme.warning, pulsing: true)
            }
            Text(reason)
                .font(Theme.body)
                .foregroundStyle(Theme.textSoft)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("\(id).reason")
            Text(waited)
                .font(Theme.mono)
                .foregroundStyle(Theme.textTertiary)
                .accessibilityIdentifier("\(id).waited")
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(fill: Theme.warningFill)
        .accessibilityElement(children: .contain)
    }
}

/// The finished run: status in icon, colour and words.
private struct ResultCard: View {
    @EnvironmentObject private var model: AppModel
    var result: RunResult
    var canChangeWords: Bool
    /// Another model to go on with.
    var offer: ModelOffer?

    private var status: TaskRecord.Status { TaskRecord.Status(result.outcome.status) }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            HStack(spacing: Theme.gapSmall) {
                Image.decorative(status.icon, size: Theme.iconProminent)
                    .foregroundStyle(status == .cancelled ? Theme.textSoft : status.color)
                Text(status.title)
                    .font(Theme.rowTitle)
                    .foregroundStyle(Theme.textPrimary)
                    .accessibilityIdentifier("run.status")
            }
            Text(model.outcomeText(result.outcome.summary))
                .font(Theme.body)
                .foregroundStyle(Theme.textSoft)
                .accessibilityIdentifier("run.result")
            let steps = OwnerText.stepsTaken(Int(result.outcome.steps), succeeded: status == .success, modelCalls: result.modelCalls)
            if steps > 0 {
                Text(OwnerText.stepsAndTime(steps: steps, ms: Int(clamping: result.outcome.durationMs)))
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .accessibilityIdentifier("run.stepsAndTime")
            }
            if let offer {
                Text(offer.text)
                    .font(Theme.body)
                    .foregroundStyle(Theme.textSoft)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("run.offer.text")
                if let button = offer.button {
                    Button(button) { model.setupPage = .model }
                        .buttonStyle(SecondaryButtonStyle())
                        .strayTapGuard()
                        .accessibilityHint("Opens the models on this iPhone.")
                        .accessibilityIdentifier("run.offer")
                }
            }
            if canChangeWords {
                Button("Change the words") { model.changeWords() }
                    .buttonStyle(SecondaryButtonStyle())
                    .strayTapGuard()
                    .accessibilityHint("Goes back to Ask with the words of this task in the field.")
                    .accessibilityIdentifier("run.changeWords")
            }
            if result.learned {
                Text("Jarvis has learned this task. Next time it goes faster, and it still asks you at the same points.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
            }
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("run.resultCard")
        // Who does not see the card come up hears it.
        .onAppear { announce("\(status.title). \(model.outcomeText(result.outcome.summary))") }
    }
}

/// "What Jarvis sees": the list of what is on the screen, from the latest prompt, the control
/// it chose highlighted.
struct SightCard: View {
    var live: LiveRun
    @Environment(\.dynamicTypeSize) private var textSize

    /// More would push the steps under it off the page.
    private static let shown = 12

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            AdaptiveStack(alignment: .firstTextBaseline) {
                Text("What Jarvis sees")
                    .font(Theme.sectionLabel)
                    .foregroundStyle(Theme.textSoft)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityAddTraits(.isHeader)
                Text(live.sightAppName ?? "")
                    .font(Theme.monoSmall)
                    .foregroundStyle(Theme.textTertiary)
                    .lineLimit(textSize.isAccessibilitySize ? 3 : 1)
                    .truncationMode(.middle)
            }
            .padding(.horizontal, 6)
            if live.sight.isEmpty {
                Text(live.steps.isEmpty ? "Reading the screen…" : "Jarvis repeats what it learned, so it did not need this list.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .padding(.horizontal, 6)
                    .frame(minHeight: 40)
            }
            ForEach(Array(live.sight.prefix(Self.shown).enumerated()), id: \.offset) { _, element in
                row(element)
            }
            if live.sight.count > Self.shown {
                Text("and \(live.sight.count - Self.shown) more")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .padding(.horizontal, 6)
            }
        }
        .padding(EdgeInsets(top: 14, leading: 10, bottom: 10, trailing: 10))
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(fill: Theme.well)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("run.sight")
    }

    private func row(_ e: PromptScreen.Element) -> some View {
        let chosen = live.chosen == e.index && live.isRunning
        return AdaptiveStack(spacing: 10) {
            HStack(spacing: 10) {
                Text("\(e.index)")
                    .font(Theme.monoSmall.weight(.medium))
                    .foregroundStyle(chosen ? Theme.primaryText : Theme.textSecondary)
                    .padding(.horizontal, 3)
                    .frame(minWidth: 22, minHeight: 22)
                    .background(RoundedRectangle(cornerRadius: Theme.radiusInner, style: .continuous)
                        .fill(chosen ? Theme.tally : Theme.raisedHigh))
                Text(OwnerText.control(e.role))
                    .font(Theme.monoSmall)
                    .foregroundStyle(Theme.textTertiary)
                    .lineLimit(1)
                    // A column at ordinary sizes ("Password field" fits).
                    .frame(width: textSize.isAccessibilitySize ? nil : 92, alignment: .leading)
            }
            Text(e.label.isEmpty ? (e.placeholder ?? "") : e.label)
                .font(Theme.meta.weight(.medium))
                .foregroundStyle(Theme.textPrimary)
                .lineLimit(textSize.isAccessibilitySize ? nil : 1)
                .frame(maxWidth: .infinity, alignment: .leading)
            if chosen, let verb = live.chosenVerb {
                Text(verb)
                    .font(Theme.monoSmall.weight(.medium))
                    .foregroundStyle(Theme.tally)
            } else if let value = e.displayValue {
                Text(value).font(Theme.monoSmall).foregroundStyle(Theme.textTertiary).lineLimit(1)
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .frame(maxWidth: .infinity, minHeight: 40, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: Theme.radiusElement, style: .continuous)
                .fill(chosen ? Theme.tally.opacity(0.12) : Color.clear)
        )
        .overlay(
            RoundedRectangle(cornerRadius: Theme.radiusElement, style: .continuous)
                .strokeBorder(chosen ? Theme.tally.opacity(0.6) : Color.clear, lineWidth: Theme.bezelWidth)
        )
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("run.sight.\(e.index)")
    }
}

/// Executed steps: check / spinner / failed mark, and where a step came from when it was not
/// worked out on the spot.
struct StepTimeline: View {
    var steps: [LiveRun.Step]
    /// How high above the line the middle of a word stands: half a capital letter of the 15 pt
    /// text. A mark's middle goes there; the spinner has no line of its own to stand on.
    @ScaledMetric(relativeTo: .subheadline) private var middle: CGFloat = 5

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(steps) { step in
                HStack(alignment: .firstTextBaseline, spacing: Theme.gap) {
                    marker(step.state)
                        .frame(minWidth: 20, minHeight: 20)
                        .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + middle }
                    TextAndTrailing {
                        Text(step.label)
                            .font(Theme.body)
                            .foregroundStyle(step.state == .running ? Theme.textPrimary : Theme.textSoft)
                            .fixedSize(horizontal: false, vertical: true)
                    } trailing: {
                        if let source = step.source.title {
                            Text(source)
                                .font(Theme.meta)
                                .foregroundStyle(Theme.textTertiary)
                        }
                    }
                }
                .frame(minHeight: 36)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(step.label)
                .accessibilityValue(spoken(step))
                .accessibilityIdentifier("run.step.\(step.id)")
            }
        }
        .padding(.horizontal, 6)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("run.steps")
    }

    /// The mark in words, for VoiceOver.
    private func spoken(_ step: LiveRun.Step) -> String {
        let state = switch step.state {
        case .done: "done"
        case .running: "running"
        case .failed: "failed"
        }
        return [state, step.source.title].compactMap { $0 }.joined(separator: ", ")
    }

    @ViewBuilder private func marker(_ state: LiveRun.StepState) -> some View {
        switch state {
        case .done:
            Image.decorative(.check, size: Theme.iconStandard).foregroundStyle(Theme.textPrimary)
        case .running:
            ProgressView().controlSize(.small).tint(Theme.tally)
        case .failed:
            Image.decorative(.error, size: Theme.iconStandard).foregroundStyle(Theme.errorText)
        }
    }
}
