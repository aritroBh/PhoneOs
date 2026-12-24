import SwiftUI
import JarvisCore
import JarvisKit

/// Ask (idle): status, the prompt, suggested tasks with a Learned/New badge, the composer.
struct AskView: View {
    @EnvironmentObject private var model: AppModel
    @State private var text = ""
    @FocusState private var composerFocused: Bool
    @State private var showingActivity = false

    /// Tasks to offer: the demo tasks in playground mode, else recent distinct tasks.
    private var suggestions: [String] {
        if model.launch.playground { return ["Turn off Wi-Fi", "Delete my account"] }
        var seen: [String] = []
        for record in model.history where !seen.contains(record.task) {
            seen.append(record.task)
            if seen.count == 3 { break }
        }
        return seen
    }

    /// Whether a learned flow exists for `task`. The core's intent key also folds spelling
    /// variants; this compares lowercase words only, which is enough for a badge.
    private func isLearned(_ task: String) -> Bool {
        let words = task.lowercased().split { !$0.isLetter && !$0.isNumber }.joined(separator: " ")
        return model.memory.flows.contains { flow in
            let key = flow.intentKey.lowercased().split { !$0.isLetter && !$0.isNumber }.joined(separator: " ")
            return !key.isEmpty && (key == words || words.contains(key))
        }
    }

    var body: some View {
        NavigationStack {
            content
                .toolbar(.hidden, for: .navigationBar)
                .navigationDestination(isPresented: $showingActivity) { ActivityView() }
        }
    }

    private var content: some View {
        VStack(spacing: 0) {
            header
            ScrollView {
                VStack(alignment: .leading, spacing: 32) {
                    VStack(alignment: .leading, spacing: Theme.gap) {
                        Text("What should I take off your hands?")
                            .font(Theme.largeTitle)
                            .tracking(Theme.largeTitleTracking)
                            .foregroundStyle(Theme.textPrimary)
                            .accessibilityIdentifier("ask.prompt")
                        Text("Jarvis reads the screen as text, taps and types for you, and stops to ask before anything risky.")
                            .font(Theme.body)
                            .foregroundStyle(Theme.textSecondary)
                    }
                    if let problem = model.settingsProblem {
                        VStack(alignment: .leading, spacing: Theme.gapSmall) {
                            Label {
                                Text(problem).font(Theme.meta)
                            } icon: {
                                Image.decorative(.warning, size: Theme.iconStandard)
                            }
                            .foregroundStyle(Theme.textPrimary)
                            if model.settingsNeedReview {
                                Button("I have reviewed my rules") { model.acknowledgeRulesReview() }
                                    .font(Theme.rowTitle)
                                    .foregroundStyle(Theme.textPrimary)
                                    .accessibilityIdentifier("ask.rulesReviewed")
                            }
                        }
                        .padding(Theme.gap)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .card(fill: Theme.warningFill, radius: Theme.radiusElement)
                        .accessibilityIdentifier("ask.settingsProblem")
                    }
                    if let error = model.setupError, error != model.settingsProblem {
                        Label {
                            Text(error).font(Theme.meta)
                        } icon: {
                            Image.decorative(.error, size: Theme.iconStandard)
                        }
                        .foregroundStyle(Theme.errorText)
                        .padding(Theme.gap)
                        .card(fill: Theme.errorFill, radius: Theme.radiusElement)
                        .accessibilityIdentifier("ask.setupError")
                    }
                    StorageCard()
                    // [setup] card
                    if !suggestions.isEmpty {
                        VStack(spacing: 10) {
                            SectionLabel(text: "Try one")
                            ForEach(Array(suggestions.enumerated()), id: \.offset) { index, task in
                                suggestionRow(task, index: index)
                            }
                        }
                    }
                }
                .padding(.horizontal, 20)
                .padding(.top, 32)
                .padding(.bottom, 24)
            }
            if let transcript = model.voiceTranscript {
                VoiceTranscriptRow(transcript: transcript)
                    .padding(.horizontal, Theme.gutter)
                    .padding(.bottom, Theme.gapSmall)
            }
            composer
        }
        .screenBackground()
    }

    private var header: some View {
        HStack {
            Text("Jarvis")
                .font(.system(size: 17, weight: .bold))
                .foregroundStyle(Theme.textPrimary)
            Spacer()
            StatusPill(status: model.live.status)
            HeaderButton(icon: .away, label: "Away mode", identifier: "ask.away") { model.requestAway() }
            HeaderButton(icon: .history, label: "Activity", identifier: "ask.history") { showingActivity = true }
        }
        .padding(.leading, 20)
        .padding(.trailing, 10)
        .padding(.top, 4)
    }

    private func suggestionRow(_ task: String, index: Int) -> some View {
        let learned = isLearned(task)
        return Button {
            model.start(task)
        } label: {
            HStack(spacing: Theme.gap) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(task).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                    Text(learned ? "Runs without the model" : "Jarvis works it out on screen")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                }
                Spacer(minLength: 8)
                Chip(text: learned ? "Learned" : "New",
                     foreground: learned ? Theme.primaryText : Theme.textSoft,
                     fill: learned ? Theme.primaryFill : Theme.raisedHigh)
            }
            .padding(.horizontal, Theme.gutter)
            .padding(.vertical, 14)
            .frame(maxWidth: .infinity, minHeight: 72, alignment: .leading)
            .card()
        }
        .buttonStyle(.plain)
        .disabled(model.isRunning)
        .accessibilityIdentifier("ask.suggestion.\(index)")
    }

    private var composer: some View {
        HStack(spacing: Theme.gapSmall) {
            TextField("", text: $text, prompt: Text("Ask Jarvis to do something").foregroundColor(Theme.textTertiary))
                .font(.system(size: 16))
                .foregroundStyle(Theme.textPrimary)
                .focused($composerFocused)
                .submitLabel(.go)
                .onSubmit(send)
                .padding(.leading, 14)
                .frame(minHeight: Theme.minTarget)
                .accessibilityLabel("Task for Jarvis")
                .accessibilityIdentifier("ask.composer")
            if model.voiceAvailable {
                // Push to talk: tap to listen, tap again to end the request. The transcript
                // then waits on the row above for Start.
                let listening = model.voicePhase == .listening
                Button { model.toggleTalk() } label: {
                    Image.decorative(listening ? .stop : .microphone, size: Theme.iconStandard)
                        .foregroundStyle(listening ? Theme.primaryText : Theme.textSoft)
                        .frame(width: Theme.minTarget, height: Theme.minTarget)
                        .background(Circle().fill(listening ? Theme.primaryFill : Theme.raisedHigh))
                }
                .buttonStyle(.plain)
                .disabled(model.isRunning)
                .accessibilityLabel(listening ? "Stop listening" : "Speak a task")
                .accessibilityIdentifier("ask.mic")
            }
            Button(action: send) {
                Image.decorative(.send, size: Theme.iconStandard)
                    .foregroundStyle(Theme.primaryText)
                    .frame(width: Theme.minTarget, height: Theme.minTarget)
                    .background(Circle().fill(Theme.primaryFill))
            }
            .buttonStyle(.plain)
            .disabled(text.trimmingCharacters(in: .whitespaces).isEmpty || model.isRunning)
            .accessibilityLabel("Start task")
            .accessibilityIdentifier("ask.send")
        }
        .padding(.horizontal, 6)
        .frame(height: Theme.composerHeight)
        .modifier(Bezeled(fill: Theme.surface, radius: Theme.radiusComposer, stroke: Theme.controlBezel))
        .padding(.horizontal, Theme.gutter)
        .padding(.bottom, 14)
        // Opened from a control or the Lock Screen widget: ready to type. Right after the app
        // or a cover came up the field does not take the focus yet, so it is asked again.
        .task(id: model.askWantsKeyboard) {
            guard model.askWantsKeyboard else { return }
            showingActivity = false
            for _ in 0..<20 where !composerFocused {
                composerFocused = true
                try? await Task.sleep(for: .milliseconds(100))
            }
            model.askWantsKeyboard = false
        }
    }

    private func send() {
        let task = text
        guard !task.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        composerFocused = false
        text = ""
        model.ask(task)
    }
}

/// A 44 pt round icon button for a screen header.
struct HeaderButton: View {
    var icon: JarvisIcon
    var label: String
    var identifier: String
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Image.decorative(icon, size: Theme.iconProminent)
                .foregroundStyle(Theme.textSoft)
                .frame(width: Theme.minTarget, height: Theme.minTarget)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityIdentifier(identifier)
    }
}

/// Ask's skill sheet: which skill (the matcher could not pick), or the values a skill needs.
struct SkillChoiceSheet: View {
    @EnvironmentObject private var model: AppModel
    var choice: SkillChoice
    @State private var values: [String: String] = [:]
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gutter) {
            switch choice {
            case .choose(let task, let candidates, let workflows):
                chooser(task: task, candidates: candidates, workflows: workflows)
            case .arguments(let task, _, let skill, let params):
                arguments(task: task, skill: skill, params: params)
            }
        }
        .padding(.horizontal, 20)
        .padding(.top, 28)
        .padding(.bottom, 12)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(Theme.sheet)
        .presentationCornerRadius(Theme.radiusSheet)
    }

    @ViewBuilder
    private func chooser(task: String, candidates: [SkillCandidate], workflows: [Workflow]) -> some View {
        Chip(text: workflows.isEmpty ? "Which skill?" : "Which one?", icon: .skills, foreground: Theme.textSoft, fill: Theme.raisedHigh)
        Text(workflows.isEmpty && candidates.count > 1 ? "“\(task)” fits more than one skill." : "“\(task)” could mean more than one thing.")
            .font(Theme.question)
            .foregroundStyle(Theme.textPrimary)
            .fixedSize(horizontal: false, vertical: true)
            .accessibilityIdentifier("skill.choice.title")
        ScrollView {
            VStack(spacing: Theme.gapSmall) {
                ForEach(workflows, id: \.id) { workflow in
                    Button {
                        model.choose(workflow: workflow)
                    } label: {
                        HStack(spacing: Theme.gap) {
                            Image.decorative(.workflows, size: Theme.iconProminent)
                                .foregroundStyle(Theme.textSoft)
                                .frame(width: Theme.rowTile, height: Theme.rowTile)
                                .modifier(Bezeled(fill: Theme.raisedHigh, radius: Theme.radiusElement + 2))
                            VStack(alignment: .leading, spacing: 2) {
                                Text(workflow.name).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                                Text("Workflow · \(workflow.steps.count) \(workflow.steps.count == 1 ? "step" : "steps")")
                                    .font(Theme.meta)
                                    .foregroundStyle(Theme.textSecondary)
                            }
                            Spacer(minLength: 8)
                            Image.decorative(.chevronRight, size: Theme.iconCompact).foregroundStyle(Theme.textTertiary)
                        }
                        .padding(.horizontal, 14)
                        .frame(minHeight: 60)
                        .card()
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("skill.choice.workflow.\(workflow.id)")
                }
                ForEach(candidates) { candidate in
                    Button {
                        model.choose(candidate, for: task)
                    } label: {
                        HStack(spacing: Theme.gap) {
                            SkillKindTile(kind: candidate.skill.kind, size: Theme.rowTile)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(candidate.skill.name).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                                Text("“\(candidate.match.matchedTrigger)”")
                                    .font(Theme.mono)
                                    .foregroundStyle(Theme.textSecondary)
                                    .lineLimit(1)
                            }
                            Spacer(minLength: 8)
                            Image.decorative(.chevronRight, size: Theme.iconCompact).foregroundStyle(Theme.textTertiary)
                        }
                        .padding(.horizontal, 14)
                        .frame(minHeight: 60)
                        .card()
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("skill.choice.\(candidate.id)")
                }
            }
        }
        Button("Just do what I said") { model.runWithoutSkill(task) }
            .buttonStyle(SecondaryButtonStyle())
            .accessibilityIdentifier("skill.choice.plain")
    }

    @ViewBuilder
    private func arguments(task: String?, skill: Skill, params: [SkillParam]) -> some View {
        Chip(text: skill.name, icon: .skills, foreground: Theme.textSoft, fill: Theme.raisedHigh)
        Text(params.count == 1 ? "One more thing" : "A few more things")
            .font(Theme.question)
            .foregroundStyle(Theme.textPrimary)
            .accessibilityIdentifier("skill.args.title")
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.gap) {
                ForEach(params, id: \.name) { param in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(param.description.isEmpty ? param.name : param.description)
                            .font(Theme.meta)
                            .foregroundStyle(Theme.textSecondary)
                        TextField("", text: Binding(get: { values[param.name] ?? "" }, set: { values[param.name] = $0 }),
                                  prompt: Text(param.name).foregroundColor(Theme.textTertiary))
                            .font(.system(size: 16))
                            .foregroundStyle(Theme.textPrimary)
                            .padding(.horizontal, 14)
                            .frame(minHeight: Theme.composerHeight)
                            .modifier(Bezeled(fill: Theme.surface, radius: Theme.radiusButton, stroke: Theme.controlBezel))
                            .accessibilityLabel(param.description.isEmpty ? param.name : param.description)
                            .accessibilityIdentifier("skill.arg.\(param.name)")
                    }
                }
                if let error {
                    InlineError(text: error, identifier: "skill.args.error")
                }
            }
        }
        HStack(spacing: Theme.gap) {
            Button("Cancel") { model.skillChoice = nil }
                .buttonStyle(SecondaryButtonStyle())
                .accessibilityIdentifier("skill.args.cancel")
            Button("Run") { error = model.submitArguments(choice, values: values) }
                .buttonStyle(PrimaryButtonStyle())
                .accessibilityIdentifier("skill.args.run")
        }
    }
}

/// What the microphone heard. A push-to-talk transcript waits here: the owner may edit it,
/// and only Start (a touch) runs it, as the owner's own words. A hands-free request is
/// shown as heard while it starts.
private struct VoiceTranscriptRow: View {
    @EnvironmentObject private var model: AppModel
    var transcript: VoiceService.Transcript
    @State private var text = ""

    /// The core's request cap (a longer request is refused, never cut).
    private static let maxChars = Int(clamping: voiceTimings().maxRequestChars)
    /// The count is shown once the transcript is long.
    private static let countFrom = 80
    /// Lines the field grows to: about 32 characters a line at 16 pt on the narrowest
    /// phone, so the cap fits with room to spare.
    private static let maxLines = 12

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            Label {
                Text(transcript.needsConfirm ? "Heard. Check it, then Start." : "Heard")
                    .font(Theme.meta)
            } icon: {
                Image.decorative(.microphone, size: Theme.iconCompact)
            }
            .foregroundStyle(Theme.textSecondary)
            if transcript.needsConfirm {
                // The whole transcript, never one line that hides its end: the field grows
                // to `Self.maxLines` (enough for the core's request cap at this font on a
                // phone) and scrolls past that.
                TextField("", text: $text, axis: .vertical)
                    .lineLimit(1...Self.maxLines)
                    .font(.system(size: 16))
                    .foregroundStyle(Theme.textPrimary)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .frame(minHeight: Theme.minTarget)
                    .modifier(Bezeled(fill: Theme.surface, radius: Theme.radiusButton, stroke: Theme.controlBezel))
                    .accessibilityLabel("What Jarvis heard")
                    .accessibilityIdentifier("voice.transcript.text")
                if text.count > Self.countFrom {
                    Text("\(text.count) of \(Self.maxChars) characters")
                        .font(Theme.meta)
                        .foregroundStyle(text.count > Self.maxChars ? Theme.textPrimary : Theme.textTertiary)
                        .accessibilityIdentifier("voice.transcript.count")
                }
                HStack(spacing: Theme.gap) {
                    Button("Discard") { model.discardVoiceTranscript() }
                        .buttonStyle(SecondaryButtonStyle())
                        .accessibilityIdentifier("voice.transcript.discard")
                    Button("Start") { model.confirmVoiceTranscript(text) }
                        .buttonStyle(PrimaryButtonStyle())
                        .disabled(text.trimmingCharacters(in: .whitespaces).isEmpty || model.isRunning)
                        .accessibilityIdentifier("voice.transcript.start")
                }
            } else {
                Text(transcript.text)
                    .font(Theme.body)
                    .foregroundStyle(Theme.textPrimary)
                    .accessibilityIdentifier("voice.transcript")
            }
        }
        .padding(Theme.gap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(radius: Theme.radiusElement)
        .onAppear { text = transcript.text }
        .onChange(of: transcript) { _, new in text = new.text }
    }
}
