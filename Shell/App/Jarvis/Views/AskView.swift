import SwiftUI
import JarvisCore
import JarvisKit

/// Ask (idle): status, the prompt, suggested tasks with a Learned/New badge, the composer.
struct AskView: View {
    @EnvironmentObject private var model: AppModel
    @State private var text = ""
    @FocusState private var composerFocused: Bool
    @State private var showingActivity = false
    /// Brings the setup's card into view when a start came to nothing.
    @State private var scroll = ScrollPosition(idType: String.self)
    @Environment(\.dynamicTypeSize) private var textSize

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
        .onChange(of: model.unstartedText, initial: true) { _, words in takeBack(words) }
        .task { await model.setup.watch() }
    }

    /// The words of a task that did not start because something is missing come back into the
    /// field, unless the owner is already writing something else.
    private func takeBack(_ words: String?) {
        guard let words else { return }
        if text.isEmpty { text = words }
        model.unstartedText = nil
    }

    private var content: some View {
        VStack(spacing: 0) {
            header
            ScrollView {
                VStack(alignment: .leading, spacing: 32) {
                    // Large text: a long transcript is taller than what is left above the
                    // composer, so it scrolls with the page.
                    if let transcript = model.voiceTranscript, textSize.isAccessibilitySize {
                        VoiceTranscriptRow(transcript: transcript)
                    }
                    VStack(alignment: .leading, spacing: Theme.gap) {
                        Text("What should Jarvis do?")
                            .font(Theme.largeTitle)
                            .tracking(Theme.largeTitleTracking)
                            .foregroundStyle(Theme.textPrimary)
                            .accessibilityAddTraits(.isHeader)
                            .accessibilityIdentifier("ask.prompt")
                        Text("Jarvis taps and types in your apps for you. Before anything risky it stops and asks.")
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
                                Button("I have checked my rules") { model.acknowledgeRulesReview() }
                                    .buttonStyle(SecondaryButtonStyle())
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
                    SetupCard().id(SetupCard.place)
                    if !suggestions.isEmpty {
                        VStack(spacing: 10) {
                            SectionLabel(text: "Try one")
                            ForEach(Array(suggestions.enumerated()), id: \.offset) { index, task in
                                suggestionRow(task, index: index)
                            }
                        }
                    }
                }
                .scrollTargetLayout()
                .padding(.horizontal, 20)
                .padding(.top, 32)
                .padding(.bottom, 24)
            }
            .scrollPosition($scroll)
            .onChange(of: model.setup.refusedStarts) { _, _ in
                showingActivity = false
                withMotion(Theme.medium) { scroll.scrollTo(id: SetupCard.place, anchor: .top) }
            }
            if let transcript = model.voiceTranscript, !textSize.isAccessibilitySize {
                VoiceTranscriptRow(transcript: transcript)
                    .padding(.horizontal, Theme.gutter)
                    .padding(.bottom, Theme.gapSmall)
            }
            composer
        }
        .screenBackground()
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text("Jarvis")
                    .font(.system(.headline, weight: .bold))
                    .foregroundStyle(Theme.textPrimary)
                Spacer()
                if !textSize.isAccessibilitySize { StatusPill(status: model.live.status) }
                HeaderButton(icon: .away, label: "Away mode", identifier: "ask.away") { model.requestAway() }
                HeaderButton(icon: .history, label: "Activity", identifier: "ask.history") { showingActivity = true }
            }
            // Large text: the status needs the whole width.
            if textSize.isAccessibilitySize { StatusPill(status: model.live.status) }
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
            TextAndTrailing {
                VStack(alignment: .leading, spacing: 3) {
                    Text(task).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                    Text(learned ? "Jarvis has done this before: it goes faster" : "Jarvis finds the way by itself")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                }
                .multilineTextAlignment(.leading)
            } trailing: {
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
        // Large text: the words get the whole width, the buttons a line of their own.
        let layout = textSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .trailing, spacing: 4)) : AnyLayout(HStackLayout(spacing: Theme.gapSmall))
        return layout {
            TextField("", text: $text, prompt: Text("Type a task").foregroundColor(Theme.textTertiary))
                .font(Theme.field)
                .foregroundStyle(Theme.textPrimary)
                .focused($composerFocused)
                .submitLabel(.go)
                .onSubmit(send)
                .padding(.leading, 14)
                .frame(maxWidth: .infinity, minHeight: Theme.minTarget)
                .contentShape([.interaction, .accessibility], Rectangle())
                .onTapGesture { composerFocused = true }
                .accessibilityLabel("Task for Jarvis")
                .accessibilityIdentifier("ask.composer")
            HStack(spacing: Theme.gapSmall) {
                if model.voiceAvailable {
                    // Push to talk: tap to listen, tap again to end the request. The transcript
                    // then waits on the row above for Start.
                    let listening = model.voicePhase == .listening
                    Button { model.toggleTalk() } label: {
                        RoundIconLabel(icon: listening ? .stop : .microphone, filled: listening)
                    }
                    .buttonStyle(.plain)
                    .disabled(model.isRunning)
                    .accessibilityLabel(listening ? "Stop listening" : "Speak a task")
                    .accessibilityIdentifier("ask.mic")
                }
                Button(action: send) { RoundIconLabel(icon: .send) }
                    .buttonStyle(.plain)
                    .disabled(text.trimmingCharacters(in: .whitespaces).isEmpty || model.isRunning)
                    .accessibilityLabel("Start task")
                    .accessibilityIdentifier("ask.send")
            }
        }
        .padding(6)
        .frame(minHeight: Theme.composerHeight)
        .modifier(Bezeled(fill: Theme.surface, radius: Theme.radiusComposer, stroke: Theme.fieldBezel))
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
        guard !text.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        // The keyboard goes in any case: the reason for a refusal is on the page behind it.
        composerFocused = false
        let answer = model.ask(text)
        if !answer.keepsWords { text = "" }
        if case .refused(let why?) = answer { announce(why) }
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
        switch choice {
        case .choose(let task, let candidates, let workflows):
            chooser(task: task, candidates: candidates, workflows: workflows)
        case .arguments(let task, _, let skill, let params):
            arguments(task: task, skill: skill, params: params)
        }
    }

    private func chooser(task: String, candidates: [SkillCandidate], workflows: [Workflow]) -> some View {
        SheetPage {
            Chip(text: workflows.isEmpty ? "Which skill?" : "Which one?", icon: .skills, foreground: Theme.textSoft, fill: Theme.raisedHigh)
            Text(workflows.isEmpty && candidates.count > 1 ? "“\(task)” fits more than one skill." : "“\(task)” could mean more than one thing.")
                .font(Theme.question)
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("skill.choice.title")
            VStack(spacing: Theme.gapSmall) {
                ForEach(workflows, id: \.id) { workflow in
                    Button {
                        model.choose(workflow: workflow)
                    } label: {
                        ChoiceRow(title: workflow.name,
                                  detail: "Workflow · \(workflow.steps.count) \(workflow.steps.count == 1 ? "step" : "steps")") {
                            Image.decorative(.workflows, size: Theme.iconProminent)
                                .foregroundStyle(Theme.textSoft)
                                .frame(width: Theme.rowTile, height: Theme.rowTile)
                                .modifier(Bezeled(fill: Theme.raisedHigh, radius: Theme.radiusElement + 2))
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("skill.choice.workflow.\(workflow.id)")
                }
                ForEach(candidates) { candidate in
                    Button {
                        model.choose(candidate, for: task)
                    } label: {
                        ChoiceRow(title: candidate.skill.name, detail: "“\(candidate.match.matchedTrigger)”") {
                            SkillKindTile(kind: candidate.skill.kind, size: Theme.rowTile)
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("skill.choice.\(candidate.id)")
                }
            }
        } buttons: {
            Button("Just do what I said") { model.runWithoutSkill(task) }
                .buttonStyle(SecondaryButtonStyle())
                .accessibilityIdentifier("skill.choice.plain")
        }
    }

    private func arguments(task: String?, skill: Skill, params: [SkillParam]) -> some View {
        SheetPage {
            Chip(text: skill.name, icon: .skills, foreground: Theme.textSoft, fill: Theme.raisedHigh)
            Text(params.count == 1 ? "Jarvis needs one more detail" : "Jarvis needs a few more details")
                .font(Theme.question)
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
                .accessibilityIdentifier("skill.args.title")
            VStack(alignment: .leading, spacing: Theme.gap) {
                ForEach(params, id: \.name) { param in
                    let name = param.description.isEmpty ? param.name.capitalized : param.description
                    VStack(alignment: .leading, spacing: 4) {
                        Text(name)
                            .font(Theme.meta)
                            .foregroundStyle(Theme.textSecondary)
                            .accessibilityHidden(true)
                        TextField("", text: Binding(get: { values[param.name] ?? "" }, set: { values[param.name] = $0 }))
                            .font(Theme.field)
                            .fieldBox(radius: Theme.radiusField)
                            .accessibilityLabel(name)
                            .accessibilityIdentifier("skill.arg.\(param.name)")
                    }
                }
                if let error {
                    InlineError(text: error, identifier: "skill.args.error")
                }
            }
        } buttons: {
            AdaptiveStack {
                Button("Cancel") { model.skillChoice = nil }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("skill.args.cancel")
                Button("Run") { error = model.submitArguments(choice, values: values) }
                    .buttonStyle(PrimaryButtonStyle())
                    .accessibilityIdentifier("skill.args.run")
            }
        }
    }
}

/// One thing to choose in Ask's sheet: a tile, its name, a line on what it is.
private struct ChoiceRow<Tile: View>: View {
    var title: String
    var detail: String
    @ViewBuilder var tile: Tile

    var body: some View {
        HStack(spacing: Theme.gap) {
            tile
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                Text(detail).font(Theme.meta).foregroundStyle(Theme.textSecondary)
            }
            .multilineTextAlignment(.leading)
            Spacer(minLength: 8)
            Image.decorative(.chevronRight, size: Theme.iconCompact).foregroundStyle(Theme.textTertiary)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(minHeight: 60)
        .card()
        .contentShape(Rectangle())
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
                    .font(Theme.field)
                    .fieldBox(radius: Theme.radiusField)
                    .accessibilityLabel("What Jarvis heard")
                    .accessibilityIdentifier("voice.transcript.text")
                if text.count > Self.countFrom {
                    Text("\(text.count) of \(Self.maxChars) characters")
                        .font(Theme.meta)
                        .foregroundStyle(text.count > Self.maxChars ? Theme.textPrimary : Theme.textTertiary)
                        .accessibilityIdentifier("voice.transcript.count")
                }
                AdaptiveStack {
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
