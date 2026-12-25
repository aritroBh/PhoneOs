import SwiftUI
import JarvisCore
import JarvisKit

/// Workflows (PLAN §2.7): a trigger and ordered steps, each step an ordinary task under your
/// rules. The list: load issues, the schedule note, one card per workflow (trigger chip,
/// step count, on/off, next run). Used inside a `NavigationStack` (the tab's, or Control's).
struct WorkflowsView: View {
    @EnvironmentObject private var model: AppModel
    @State private var editing: WorkflowDraft?
    /// Pushed from Control (playground builds): keep the bar for the back button.
    var pushed = false

    private var hasSchedules: Bool {
        model.workflowList.contains { if case .schedule = $0.trigger { true } else { false } }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.gap) {
                HStack {
                    Text("Workflows")
                        .font(Theme.largeTitle)
                        .tracking(Theme.largeTitleTracking)
                        .foregroundStyle(Theme.textPrimary)
                        .accessibilityAddTraits(.isHeader)
                        .accessibilityIdentifier("workflows.title")
                    Spacer()
                    Button {
                        editing = WorkflowDraft()
                    } label: {
                        RoundIconLabel(icon: .plus, size: Theme.iconProminent)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("New workflow")
                    .accessibilityIdentifier("workflows.new")
                }
                .padding(.bottom, 4)

                if !model.workflowIssues.isEmpty {
                    LoadIssuesBanner(issues: model.workflowIssues, what: "workflows")
                }
                if let error = model.setupError, !model.showingWorkflowRun {
                    InlineError(text: error, identifier: "workflows.error")
                }
                if model.workflowList.isEmpty {
                    emptyState
                    examples
                }
                LongList(count: model.workflowList.count, spacing: Theme.gap) {
                    ForEach(model.workflowList, id: \.id) { workflow in
                        WorkflowCard(workflow: workflow)
                    }
                }
                if hasSchedules {
                    ScheduleNote().padding(.top, 4)
                }
            }
            .padding(.horizontal, Theme.gutter)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .toolbar(pushed ? .visible : .hidden, for: .navigationBar)
        .onAppear { model.refreshWorkflows() }
        .sheet(item: Binding(
            get: { editing.map { EditingWorkflow(draft: $0) } },
            set: { editing = $0?.draft }
        )) { item in
            WorkflowEditorView(initial: item.draft)
                .runBehindSheet()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
    }

    private var emptyState: some View {
        EmptyCard(title: "No workflows yet",
                  text: "A workflow does several tasks in a row. Make one with +: say when it starts (by hand, with a phrase, at a time, or from Shortcuts) and what it does. Jarvis still asks before anything risky.",
                  identifier: "workflows.empty")
    }

    /// Workflows to start from: a tap opens one in the form, where the owner changes it, saves it
    /// or leaves it.
    private var examples: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            SectionLabel(text: "Or start from an example")
            ForEach(Array(WorkflowDraft.examples.enumerated()), id: \.offset) { index, example in
                Button {
                    editing = example
                } label: {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(example.name).font(Theme.skillTitle).foregroundStyle(Theme.textPrimary)
                        Text("\(example.trigger.core.summary) · \(OwnerText.steps(example.steps.count))")
                            .font(Theme.meta)
                            .foregroundStyle(Theme.textSecondary)
                    }
                    .multilineTextAlignment(.leading)
                    .padding(14)
                    .frame(maxWidth: .infinity, minHeight: Theme.minTarget, alignment: .leading)
                    .card()
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("workflows.example.\(index)")
            }
        }
    }
}

/// What iOS allows for schedules, said plainly.
struct ScheduleNote: View {
    var body: some View {
        Label {
            Text("Times only work while Jarvis is open. For when it is closed, make an automation in the Shortcuts app that runs “Run Jarvis workflow” with the workflow's name. iOS may then ask you to open Jarvis. With both, it still runs only once.")
                .font(Theme.meta)
                .fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image.decorative(.info, size: Theme.iconStandard)
        }
        .foregroundStyle(Theme.textSecondary)
        .padding(Theme.gap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(radius: Theme.radiusElement)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("workflows.scheduleNote")
    }
}

/// `WorkflowDraft` has no stable identity while new; the sheet needs one.
private struct EditingWorkflow: Identifiable {
    var draft: WorkflowDraft
    var id: String { draft.id ?? "new" }
}

/// One workflow in the list: name, trigger chip, step count, next run, on/off.
private struct WorkflowCard: View {
    @EnvironmentObject private var model: AppModel
    var workflow: Workflow
    /// Why the switch went back.
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            row
            if let missed = model.missedRuns[workflow.id] {
                MissedRunRow(workflow: workflow, missed: missed) { error = model.startWorkflow(workflow.id) }
            }
            if let error { InlineError(text: error, identifier: "workflows.error.\(workflow.id)") }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }

    private var row: some View {
        HStack(alignment: .center, spacing: Theme.gap) {
            NavigationLink {
                WorkflowDetailView(workflowID: workflow.id)
            } label: {
                VStack(alignment: .leading, spacing: 6) {
                    Text(workflow.name)
                        .font(Theme.skillTitle)
                        .foregroundStyle(workflow.enabled ? Theme.textPrimary : Theme.textTertiary)
                    Text("\(workflow.trigger.summary) · \(OwnerText.steps(workflow.steps.count))")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                    NextRunLabel(workflow: workflow, identifier: "workflows.next.\(workflow.id)")
                }
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, minHeight: Theme.minTarget, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("workflows.row.\(workflow.id)")
            Toggle(isOn: Binding(
                get: { workflow.enabled },
                set: { on in error = model.setWorkflowEnabled(on, id: workflow.id) }
            )) {
                Text(workflow.name)
            }
            .labelsHidden()
            .tint(Theme.connected)
            .accessibilityLabel(workflow.name)
            .accessibilityIdentifier("workflows.toggle.\(workflow.id)")
        }
    }
}

/// "Did not run. Jarvis was not open at 7:30 AM.", and the button that runs it after all. Nothing
/// else makes up for a missed time.
private struct MissedRunRow: View {
    @EnvironmentObject private var model: AppModel
    var workflow: Workflow
    var missed: MissedRun
    var run: () -> Void

    var body: some View {
        TextAndTrailing {
            Label {
                Text("Did not run. \(missed.sentence(today: LocalTime(date: Date()).localMinute))")
                    .foregroundStyle(Theme.textSoft)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
            } icon: {
                Image.decorative(.clock, size: Theme.iconCompact).foregroundStyle(Theme.warning)
            }
            .font(Theme.meta)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("workflows.missed.\(workflow.id)")
        } trailing: {
            Button(action: run) {
                Text("Run now")
                    .font(Theme.meta.weight(.semibold))
                    .foregroundStyle(Theme.textPrimary)
                    .padding(.horizontal, 14)
                    .frame(minHeight: Theme.minTarget)
                    .modifier(Bezeled(fill: Theme.raisedHigh, radius: Theme.radiusElement))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(model.isRunning)
            .accessibilityLabel("Run \(workflow.name) now")
            .accessibilityIdentifier("workflows.missed.run.\(workflow.id)")
        }
    }
}

/// "Next run today 5:30 PM" of a workflow with a schedule that is on. Looked up again every
/// minute while it is on the screen: nothing else tells it that the time has passed.
private struct NextRunLabel: View {
    @EnvironmentObject private var model: AppModel
    var workflow: Workflow
    var identifier: String

    var body: some View {
        if workflow.enabled, case .schedule = workflow.trigger {
            TimelineView(.everyMinute) { context in
                if let minutes = model.minutesUntilNextRun(workflow, now: context.date) {
                    Text("Next run \(NextRunText.format(minutes: minutes, now: context.date))")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSoft)
                        .accessibilityIdentifier(identifier)
                }
            }
        }
    }
}

extension Trigger {
    /// "Run by hand", "When you say “goodnight”", "Weekdays at 7:30 AM", "From Shortcuts: arrive-home".
    var summary: String {
        switch self {
        case .manual: return "Run by hand"
        case .phrase(let text): return "When you say \u{201C}\(text)\u{201D}"
        case .schedule(let s): return "\(Self.days(s.days)) at \(Self.time(hour: Int(s.hour), minute: Int(s.minute)))"
        case .external(let key): return "From Shortcuts: \(key)"
        }
    }

    var icon: JarvisIcon {
        switch self {
        case .manual: .play
        case .phrase: .phrase
        case .schedule: .clock
        case .external: .shortcut
        }
    }

    static func days(_ days: [Weekday]) -> String {
        let set = Set(days.map(WeekdayOption.init))
        if set.count == 7 { return "Every day" }
        if set == Set(WeekdayOption.weekdays) { return "Weekdays" }
        if set == [.sat, .sun] { return "Weekends" }
        return WeekdayOption.allCases.filter(set.contains).map(\.short).joined(separator: ", ")
    }

    static func time(hour: Int, minute: Int) -> String {
        var parts = DateComponents()
        parts.hour = hour
        parts.minute = minute
        guard let date = Calendar.current.date(from: parts) else { return String(format: "%02d:%02d", hour, minute) }
        return date.formatted(date: .omitted, time: .shortened)
    }
}

extension StepDraft.Kind {
    var icon: JarvisIcon {
        switch self {
        case .runSkill: .skills
        case .runTask: .ask
        case .stopUnless: .condition
        case .askOwner: .askOwner
        case .notify: .notify
        case .wait: .wait
        }
    }
}

extension Step {
    /// The node's second line. `skillName` gives the name of the skill with an id.
    func detail(skillName: (String) -> String?) -> String {
        func from(_ text: String, _ onScreen: Bool) -> String {
            onScreen ? "\(text) (starts with the app that is open)" : text
        }
        switch self {
        case .runSkill(let id, let args, let onScreen):
            let name = skillName(id) ?? (id.isEmpty ? "No skill chosen" : "A skill that is not there any more")
            let values = args.sorted { $0.key < $1.key }.map { "\($0.key): \($0.value)" }.joined(separator: ", ")
            return from(args.isEmpty ? name : "\(name) (\(values))", onScreen)
        case .runTask(let text, let onScreen): return from(text, onScreen)
        case .askOwner(let question): return question
        case .notify(let text, let withResult): return withResult ? "\(text) (and what came out)" : text
        case .wait(let ms):
            let seconds = Int(ms / 1_000)
            return OwnerText.duration(ms: seconds * 1_000)
        case .stopUnless(let condition):
            switch condition {
            case .lastSucceeded: return "That worked"
            case .ownerSaidYes: return "You said yes"
            case .lastSummaryContains(let text): return "The result mentions \u{201C}\(text)\u{201D}"
            }
        }
    }
}

extension WorkflowStatus {
    var title: String {
        switch self {
        case .succeeded: "Done"
        case .completedWithFailures: "Done, but not every step worked"
        case .failed: "Failed"
        case .stopped: "Stopped by a condition"
        case .cancelled: "Stopped"
        case .blocked: "Blocked"
        case .interrupted: "Interrupted"
        }
    }

    var isGood: Bool { self == .succeeded }
}

// MARK: - The node chain

/// One node of the vertical chain: icon tile, kind, detail, and a line to the next node.
struct WorkflowNode: View {
    var icon: JarvisIcon
    var title: String
    var detail: String
    var state: WorkflowRunner.StepState?
    var isLast: Bool
    var identifier: String

    private var stateText: String? {
        switch state {
        case .pending?: "not run"
        case .running?: "running"
        case .done?: "done"
        case .failed?: "failed"
        case .stoppedHere?: "stopped here"
        case nil: nil
        }
    }

    var body: some View {
        HStack(alignment: .top, spacing: Theme.gap) {
            VStack(spacing: 0) {
                Image.decorative(icon, size: Theme.iconStandard)
                    .foregroundStyle(state == .running ? Theme.tally : Theme.textSoft)
                    .frame(width: Theme.rowTile, height: Theme.rowTile)
                    .modifier(Bezeled(fill: Theme.raisedHigh, radius: Theme.radiusElement,
                                      stroke: state == .running ? Theme.tally.opacity(0.6) : Theme.bezel))
                if !isLast {
                    Rectangle().fill(Theme.bezel).frame(width: 1).frame(minHeight: 18, maxHeight: .infinity)
                }
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(Theme.sectionLabel).foregroundStyle(Theme.textSecondary)
                Text(detail).font(Theme.body).foregroundStyle(Theme.textPrimary).fixedSize(horizontal: false, vertical: true)
            }
            .padding(.top, 2)
            Spacer(minLength: 8)
            if let state {
                marker(state).padding(.top, 8)
            }
        }
        .padding(.bottom, isLast ? 0 : 6)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([title, detail, stateText].compactMap { $0 }.joined(separator: ", "))
        .accessibilityIdentifier(identifier)
    }

    @ViewBuilder private func marker(_ state: WorkflowRunner.StepState) -> some View {
        switch state {
        case .pending:
            Image.decorative(.hollowDot, size: Theme.iconCompact).foregroundStyle(Theme.textTertiary)
        case .running:
            ProgressView().controlSize(.small).tint(Theme.tally)
        case .done:
            Image.decorative(.check, size: Theme.iconStandard).foregroundStyle(Theme.textPrimary)
        case .failed:
            Image.decorative(.error, size: Theme.iconStandard).foregroundStyle(Theme.errorText)
        case .stoppedHere:
            Image.decorative(.stop, size: Theme.iconCompact).foregroundStyle(Theme.textSoft)
        }
    }
}

/// The trigger and every step as a chain.
struct WorkflowChain: View {
    @EnvironmentObject private var model: AppModel
    var workflow: Workflow
    var states: [WorkflowRunner.StepState]?
    var prefix: String

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            WorkflowNode(icon: workflow.trigger.icon, title: "Starts", detail: workflow.trigger.summary, state: nil,
                         isLast: workflow.steps.isEmpty, identifier: "\(prefix).trigger")
            ForEach(Array(workflow.steps.enumerated()), id: \.offset) { index, step in
                WorkflowNode(icon: step.kind.icon, title: step.kind.title, detail: step.detail { id in model.skillList.first { $0.id == id }?.name },
                             state: states.flatMap { $0.indices.contains(index) ? $0[index] : nil },
                             isLast: index == workflow.steps.count - 1, identifier: "\(prefix).step.\(index)")
            }
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("\(prefix).chain")
    }
}

// MARK: - Detail

struct WorkflowDetailView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    var workflowID: String
    @State private var editing: WorkflowDraft?
    @State private var confirmingDelete = false
    @State private var error: String?

    private var workflow: Workflow? { model.workflowList.first { $0.id == workflowID } }

    var body: some View {
        Group {
            if let workflow {
                content(workflow)
            } else {
                Text("This workflow is gone.")
                    .font(Theme.body)
                    .foregroundStyle(Theme.textSecondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.visible, for: .navigationBar)
        .toolbar {
            if let workflow {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Edit") { editing = WorkflowDraft(workflow: workflow, skills: model.skillList) }
                        .accessibilityIdentifier("workflow.detail.edit")
                }
            }
        }
        .sheet(item: Binding(
            get: { editing.map { EditingWorkflow(draft: $0) } },
            set: { editing = $0?.draft }
        )) { item in
            WorkflowEditorView(initial: item.draft)
                .runBehindSheet()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
        .alert("Delete this workflow?", isPresented: $confirmingDelete) {
            Button("Delete", role: .destructive) {
                if let message = model.deleteWorkflow(id: workflowID) { error = message } else { dismiss() }
            }
            .accessibilityIdentifier("workflow.detail.confirmDelete")
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("It no longer starts, by hand or by itself. What it did stays in Activity.")
        }
    }

    private func content(_ workflow: Workflow) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.gutter) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(workflow.name)
                        .font(Theme.detailTitle)
                        .tracking(Theme.detailTitleTracking)
                        .foregroundStyle(Theme.textPrimary)
                        .accessibilityAddTraits(.isHeader)
                        .accessibilityIdentifier("workflow.detail.name")
                    Text(workflow.runs == 0 ? "Not run yet" : "Ran \(workflow.runs) \(workflow.runs == 1 ? "time" : "times")")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                }
                .padding(.horizontal, 4)

                WorkflowChain(workflow: workflow, states: nil, prefix: "workflow.detail")

                NextRunLabel(workflow: workflow, identifier: "workflow.detail.next")
                    .padding(.horizontal, 4)
                if case .schedule = workflow.trigger { ScheduleNote() }
                if case .external(let key) = workflow.trigger {
                    Text("In the Shortcuts app, make an automation (a time, arriving, leaving, the charger) that runs “Run Jarvis workflow” with the word \u{201C}\(key)\u{201D}.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textSecondary)
                        .padding(.horizontal, 4)
                        .fixedSize(horizontal: false, vertical: true)
                }

                let warnings = model.workflowWarnings(workflow)
                if !warnings.isEmpty {
                    WarningList(warnings: warnings, identifier: "workflow.detail.warnings")
                }

                if let outcome = workflow.lastOutcome {
                    VStack(alignment: .leading, spacing: 4) {
                        SectionLabel(text: "Last run")
                        HStack(spacing: Theme.gapSmall) {
                            let status = TaskRecord.Status(outcome.status)
                            Image.decorative(status.icon, size: Theme.iconStandard)
                                .foregroundStyle(status == .cancelled ? Theme.textSoft : status.color)
                            Text(outcome.status.title).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                        }
                        Text(model.outcomeText(outcome.summary)).font(Theme.body).foregroundStyle(Theme.textSoft)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(Theme.gutter)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .card()
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("workflow.detail.lastOutcome")
                }

                VStack(spacing: 0) {
                    Toggle(isOn: Binding(
                        get: { workflow.enabled },
                        set: { on in error = model.setWorkflowEnabled(on, id: workflow.id) }
                    )) {
                        Text("Use this workflow").font(Theme.body).foregroundStyle(Theme.textPrimary)
                    }
                    .tint(Theme.connected)
                    .padding(.horizontal, Theme.gutter)
                    .frame(minHeight: 52)
                    .accessibilityIdentifier("workflow.detail.enabled")
                }
                .card()

                if let error {
                    InlineError(text: error, identifier: "workflow.detail.error")
                }

                Button {
                    error = model.startWorkflow(workflow.id)
                } label: {
                    Label {
                        Text("Run now")
                    } icon: {
                        Image.decorative(.play, size: Theme.iconStandard)
                    }
                }
                .buttonStyle(PrimaryButtonStyle())
                .disabled(!workflow.enabled || model.isRunning)
                .accessibilityIdentifier("workflow.detail.run")

                Button {
                    confirmingDelete = true
                } label: {
                    Label {
                        Text("Delete workflow")
                    } icon: {
                        Image.decorative(.trash, size: Theme.iconStandard)
                    }
                }
                .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
                .accessibilityIdentifier("workflow.detail.delete")
            }
            .padding(.horizontal, Theme.gutter)
            .padding(.top, 8)
            .padding(.bottom, 24)
        }
    }
}

/// What will make a step fail when the workflow runs, or run against the owner's answer.
struct WarningList: View {
    var warnings: [String]
    var identifier: String

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            HStack(spacing: Theme.gapSmall) {
                Image.decorative(.warning, size: Theme.iconStandard).foregroundStyle(Theme.warning)
                Text("Check these steps").font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
            }
            ForEach(Array(warnings.enumerated()), id: \.offset) { _, line in
                Text(line).font(Theme.meta).foregroundStyle(Theme.textSoft).fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(fill: Theme.warningFill)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(identifier)
    }
}

// MARK: - Editor

/// Create or edit a workflow. Every rule is the core's: Save sends the draft, and what the core
/// refuses appears next to what it is about; warnings about skills show as you edit.
struct WorkflowEditorView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var draft: WorkflowDraft
    /// What the form opened with: as long as nothing was changed, a swipe closes it.
    @State private var initial: WorkflowDraft
    @State private var error: WorkflowLibraryError?
    /// What Save refused. The message goes with the first change: "The name is still empty" stood
    /// beside a name that had just been typed.
    @State private var refused: WorkflowDraft?
    /// How often Save was refused: each time the form shows where.
    @State private var refusals = 0
    /// Saved, and on its way out: a second tap on Save would make a second workflow.
    @State private var isSaved = false

    init(initial: WorkflowDraft) {
        _draft = State(initialValue: initial)
        _initial = State(initialValue: initial)
    }

    private var problem: String? { draft == refused ? error?.ownerText : nil }

    private func message(for field: WorkflowField) -> String? { error?.field == field ? problem : nil }

    var body: some View {
        NavigationStack {
            EditorPage(refusals: refusals, problem: problem) {
                if let general = message(for: .general) {
                    InlineError(text: general, identifier: "workflow.edit.error.general")
                }
                EditorSection(title: "Name") {
                    EditorField(label: "Name", placeholder: "Evening commute", text: $draft.name, identifier: "workflow.edit.name")
                    if let m = message(for: .name) { InlineError(text: m, identifier: "workflow.edit.error.name") }
                }
                EditorSection(title: "Starts") {
                    triggerEditor
                    if let m = message(for: .trigger) { InlineError(text: m, identifier: "workflow.edit.error.trigger") }
                }
                EditorSection(title: "Steps") {
                    ForEach(Array(draft.steps.enumerated()), id: \.element.id) { index, _ in
                        StepEditor(draft: $draft, index: index, error: message(for: .step(index)))
                    }
                    AddRowButton(title: "Add a step", identifier: "workflow.edit.addStep") { draft.steps.append(StepDraft(kind: .notify)) }
                    if let m = message(for: .steps) { InlineError(text: m, identifier: "workflow.edit.error.steps") }
                }
                EditorSection(title: "If a step fails") {
                    HStack(spacing: Theme.gapSmall) {
                        ChoiceChip(title: "Stop", selected: draft.onFailure == .stop, identifier: "workflow.edit.onFailure.stop") {
                            draft.onFailure = .stop
                        }
                        ChoiceChip(title: "Go on", selected: draft.onFailure == .continue, identifier: "workflow.edit.onFailure.continue") {
                            draft.onFailure = .continue
                        }
                    }
                    Text("If you stop a step, your rules block it, or the phone stays locked, the workflow always ends.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textTertiary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                let warnings = model.workflowWarnings(draft)
                if !warnings.isEmpty {
                    WarningList(warnings: warnings, identifier: "workflow.edit.warnings")
                }
            }
            .screenBackground()
            .navigationTitle(draft.id == nil ? "New workflow" : "Edit workflow")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .accessibilityIdentifier("workflow.edit.cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") { save() }
                        .accessibilityIdentifier("workflow.edit.save")
                }
            }
        }
        .presentationBackground(Theme.ground)
        .interactiveDismissDisabled(draft != initial)
    }

    @ViewBuilder private var triggerEditor: some View {
        FlowLayout(spacing: Theme.gapSmall) {
            ForEach(TriggerDraft.Kind.allCases) { kind in
                ChoiceChip(title: kind.title, selected: draft.trigger.kind == kind, identifier: "workflow.edit.trigger.\(kind.rawValue)") {
                    draft.trigger.kind = kind
                }
            }
        }
        switch draft.trigger.kind {
        case .manual:
            Text("Starts only when you tap Run now, or from a device you paired.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
        case .phrase:
            EditorField(label: "Phrase", placeholder: "goodnight", text: $draft.trigger.phrase, identifier: "workflow.edit.phrase")
            Text("Type or say it on Ask, say it after “Hey Jarvis”, or tell Siri “Ask Jarvis”.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
        case .schedule:
            FlowLayout(spacing: Theme.gapSmall) {
                ForEach(WeekdayOption.allCases) { day in
                    ChoiceChip(title: day.short, selected: draft.trigger.days.contains(day),
                               identifier: "workflow.edit.day.\(day.short.lowercased())") {
                        if draft.trigger.days.contains(day) { draft.trigger.days.remove(day) } else { draft.trigger.days.insert(day) }
                    }
                }
            }
            DatePicker("Time", selection: Binding(
                get: {
                    Calendar.current.date(from: DateComponents(hour: draft.trigger.hour, minute: draft.trigger.minute)) ?? Date()
                },
                set: { date in
                    let parts = Calendar.current.dateComponents([.hour, .minute], from: date)
                    draft.trigger.hour = parts.hour ?? 0
                    draft.trigger.minute = parts.minute ?? 0
                }
            ), displayedComponents: .hourAndMinute)
            .font(Theme.body)
            .foregroundStyle(Theme.textPrimary)
            .padding(.horizontal, Theme.gutter)
            .frame(minHeight: 52)
            .card()
            // iOS leaves the picker itself without a name; only its button says the time.
            .accessibilityLabel("Time")
            .accessibilityIdentifier("workflow.edit.time")
            ScheduleNote()
        case .external:
            EditorField(label: "Word for Shortcuts", placeholder: "arrive-home", text: $draft.trigger.key, identifier: "workflow.edit.key")
            Text("Choose a word. In the Shortcuts app, make an automation (a time, arriving, leaving, the charger) that runs “Run Jarvis workflow” with it.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func save() {
        guard !isSaved else { return }
        switch model.saveWorkflow(draft) {
        case .success:
            isSaved = true
            error = nil
            dismiss()
        case .failure(let failure):
            withMotion(Theme.fast) {
                error = failure
                refused = draft
            }
            refusals += 1
        }
    }
}

/// A selectable chip (filters, trigger kinds, step kinds, days, choices): white when selected,
/// in a target at least 44 pt high and wide.
struct ChoiceChip: View {
    var title: String
    var icon: JarvisIcon?
    var selected: Bool
    var identifier: String
    var action: () -> Void
    @Environment(\.accessibilityDifferentiateWithoutColor) private var differentiate

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                // Differentiate Without Color: a sign besides the white.
                if selected && differentiate { Image.decorative(.check, size: Theme.iconCompact) }
                if let icon { Image.decorative(icon, size: Theme.iconCompact) }
                Text(title).font(Theme.meta.weight(.semibold)).multilineTextAlignment(.leading)
            }
            .foregroundStyle(selected ? Theme.primaryText : Theme.textSoft)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .frame(minWidth: Theme.minTarget, minHeight: Theme.filterHeight)
            .modifier(Bezeled(fill: selected ? Theme.primaryFill : Theme.surface, radius: Theme.radiusChip,
                              stroke: selected ? .clear : Theme.controlBezel))
            .frame(minHeight: Theme.minTarget)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier(identifier)
    }
}

/// The skills to choose from for a step. The form is drawn again for every key typed in it; this
/// part, which can be hundreds of chips, only when the skills or the choice change.
private struct SkillChoices: View, Equatable {
    let skills: [Skill]
    let selected: String
    let prefix: String
    let choose: (Skill) -> Void

    nonisolated static func == (a: Self, b: Self) -> Bool {
        a.selected == b.selected && a.prefix == b.prefix && a.skills == b.skills
    }

    var body: some View {
        FlowLayout(spacing: 6) {
            ForEach(skills, id: \.id) { skill in
                ChoiceChip(title: skill.name, selected: selected == skill.id, identifier: "\(prefix).\(skill.id)") { choose(skill) }
            }
        }
    }
}

/// One step row in the editor: kind chips, the kind's fields, move up/down, remove.
private struct StepEditor: View {
    @EnvironmentObject private var model: AppModel
    @Binding var draft: WorkflowDraft
    var index: Int
    var error: String?

    /// Guarded: a removed row can be read once more while SwiftUI updates.
    private var step: Binding<StepDraft> {
        Binding(
            get: { draft.steps.indices.contains(index) ? draft.steps[index] : StepDraft() },
            set: { if draft.steps.indices.contains(index) { draft.steps[index] = $0 } }
        )
    }

    private let id = { (index: Int, part: String) in "workflow.edit.step.\(index).\(part)" }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            HStack {
                Text("Step \(index + 1)").font(Theme.sectionLabel).foregroundStyle(Theme.textSecondary)
                Spacer()
                iconButton(.moveUp, "Move step \(index + 1) up", id(index, "up"), enabled: index > 0) {
                    draft.moveStep(at: index, by: -1)
                }
                iconButton(.chevronDown, "Move step \(index + 1) down", id(index, "down"), enabled: index < draft.steps.count - 1) {
                    draft.moveStep(at: index, by: 1)
                }
                iconButton(.remove, "Remove step \(index + 1)", id(index, "remove"), enabled: draft.steps.count > 1) {
                    if draft.steps.indices.contains(index) { draft.steps.remove(at: index) }
                }
            }
            FlowLayout(spacing: 6) {
                ForEach(StepDraft.Kind.allCases) { kind in
                    ChoiceChip(title: kind.title, icon: kind.icon, selected: step.wrappedValue.kind == kind,
                               identifier: id(index, "kind.\(kind.rawValue)")) {
                        step.wrappedValue.kind = kind
                    }
                }
            }
            fields
            if let error { InlineError(text: error, identifier: id(index, "error")) }
        }
        .padding(Theme.gap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(id(index, "row"))
    }

    /// The placeholder of the step's one text field, for the kinds that have it.
    private var textPlaceholder: String? {
        switch step.wrappedValue.kind {
        case .runTask: "What Jarvis should do"
        case .askOwner: "A yes/no question for you"
        case .notify: "Notification text"
        case .wait, .stopUnless, .runSkill: nil
        }
    }

    @ViewBuilder private var fields: some View {
        // One text field for task, question and notification, in the same place for all
        // three: switching between them changes its placeholder, never replaces the field
        // (a replaced field could not be focused by a tap that came right after the switch,
        // simulator runs 9, 10 and 76), and the text is kept across kinds.
        if let placeholder = textPlaceholder {
            EditorField(label: placeholder, placeholder: placeholder, text: step.text, identifier: id(index, "text"))
        }
        switch step.wrappedValue.kind {
        case .runTask:
            startsOnScreen
        case .askOwner:
            EmptyView()
        case .notify:
            saysTheResult
        case .wait:
            Stepper(value: step.waitSeconds, in: 1...1_800, step: step.wrappedValue.waitSeconds >= 60 ? 30 : 5) {
                TextAndTrailing {
                    Text("Wait").font(Theme.body).foregroundStyle(Theme.textPrimary)
                } trailing: {
                    Text(OwnerText.duration(ms: step.wrappedValue.waitSeconds * 1_000)).font(Theme.meta).foregroundStyle(Theme.textSoft)
                }
            }
            .frame(minHeight: Theme.minTarget)
            .accessibilityIdentifier(id(index, "wait"))
        case .stopUnless:
            FlowLayout(spacing: 6) {
                ForEach(StepDraft.ConditionKind.allCases) { condition in
                    ChoiceChip(title: condition.title, selected: draft.condition(ofStep: index) == condition,
                               identifier: id(index, "condition.\(condition.rawValue)")) {
                        step.wrappedValue.condition = condition
                    }
                }
            }
            if draft.condition(ofStep: index) == .lastSummaryContains {
                EditorField(placeholder: "Words in the last result", text: step.conditionText, identifier: id(index, "conditionText"))
                Text("Jarvis writes the result itself. Use this to save time, not to be safe.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        case .runSkill:
            if model.skillList.isEmpty {
                Text("There are no skills yet. Make one in Skills.").font(Theme.meta).foregroundStyle(Theme.textTertiary)
            }
            SkillChoices(skills: model.skillList, selected: step.wrappedValue.skillId, prefix: id(index, "skill")) {
                step.wrappedValue.choose($0)
            }
            .equatable()
            if let skill = model.skillList.first(where: { $0.id == step.wrappedValue.skillId }) {
                ForEach(skill.params, id: \.name) { param in
                    EditorField(label: param.description.isEmpty ? param.name : param.description,
                                placeholder: param.description.isEmpty ? param.name : param.description,
                                text: Binding(
                                    get: { step.wrappedValue.args[param.name] ?? "" },
                                    set: { step.wrappedValue.args[param.name] = $0 }
                                ),
                                identifier: id(index, "arg.\(param.name)"))
                }
            }
            startsOnScreen
        }
    }

    /// Whether a notification passes on what the last task answered.
    private var saysTheResult: some View {
        Toggle(isOn: step.withResult) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Say what came out").font(Theme.body).foregroundStyle(Theme.textPrimary)
                Text("Adds the answer of the task before it: \u{201C}Weather: 12 degrees, rain\u{201D}. While the phone is locked, and for apps on Step by step, it says \u{201C}Open Jarvis to read it.\u{201D}")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .tint(Theme.connected)
        .accessibilityIdentifier(id(index, "withResult"))
    }

    /// Whether a task or a skill means what is on the screen.
    private var startsOnScreen: some View {
        Toggle(isOn: step.onScreen) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Start with the app that is open").font(Theme.body).foregroundStyle(Theme.textPrimary)
                Text("For a step like \u{201C}save this page\u{201D}. Otherwise Jarvis begins on its own page and reads nothing of that app.")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .tint(Theme.connected)
        .frame(minHeight: Theme.minTarget)
        .accessibilityIdentifier(id(index, "onScreen"))
    }

    private func iconButton(_ icon: JarvisIcon, _ label: String, _ identifier: String, enabled: Bool,
                            action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image.decorative(icon, size: Theme.iconStandard)
                .foregroundStyle(enabled ? Theme.textSoft : Theme.textUnavailable)
                .frame(width: Theme.minTarget, height: Theme.minTarget)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .accessibilityLabel(label)
        .accessibilityIdentifier(identifier)
    }
}

// MARK: - Run view

/// A workflow running (or its result): the chain with each step's state, what happens now,
/// the session inside (the run view's step timeline and what Jarvis sees), Stop; then the
/// outcome.
struct WorkflowRunView: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        VStack(spacing: Theme.gutter) {
            if let progress = model.workflowProgress {
                content(progress)
            } else {
                Text(model.isRunning ? "Starting…" : "Nothing runs.").font(Theme.body).foregroundStyle(Theme.textSecondary)
                Spacer()
            }
            controls
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.top, 20)
        .padding(.bottom, 12)
        .screenBackground(underBars: false)
        .questionWaits()
        .ownerPrompts(active: model.covers.shown == .workflow)
    }

    @ViewBuilder private func content(_ progress: WorkflowRunner.Progress) -> some View {
        let now = WorkflowNow(progress, live: model.live)
        AdaptiveStack {
            Chip(text: progress.isRunning ? "Running workflow" : "Workflow", icon: .workflows,
                 foreground: progress.isRunning ? Theme.tally : Theme.textSoft, fill: Theme.raised)
                .frame(maxWidth: .infinity, alignment: .leading)
            if case .remote(_, _, let name) = progress.origin, let name {
                Text("From \(name)").font(Theme.meta).foregroundStyle(Theme.textSecondary)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        ScrollView {
            VStack(spacing: Theme.gutter) {
                Text(progress.workflow.name)
                    .font(Theme.runTitle)
                    .tracking(Theme.runTitleTracking)
                    .foregroundStyle(Theme.textPrimary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("workflow.run.title")
                if let outcome = progress.outcome {
                    outcomeCard(outcome)
                } else if let at = model.startsAt {
                    StartsSoon(at: at)
                } else if model.live.waitsForOwner {
                    OwnerWait(live: model.live)
                } else {
                    activityLine(now)
                }
                WorkflowChain(workflow: progress.workflow, states: progress.states, prefix: "workflow.run")
                if !progress.notes.isEmpty {
                    VStack(alignment: .leading, spacing: 6) {
                        SectionLabel(text: "Notifications")
                        ForEach(Array(progress.notes.enumerated()), id: \.offset) { index, note in
                            Label {
                                Text(note).font(Theme.body).fixedSize(horizontal: false, vertical: true)
                            } icon: {
                                Image.decorative(.notify, size: Theme.iconCompact)
                            }
                            .foregroundStyle(Theme.textSoft)
                            .accessibilityIdentifier("workflow.run.note.\(index)")
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                // The step that is a task: live, and until the next one a replay of it, also when
                // the workflow has ended.
                if model.showsTask(of: progress) {
                    VStack(alignment: .leading, spacing: Theme.gapSmall) {
                        if model.live.result == nil {
                            TextAndTrailing {
                                StatusPill(status: now.status, isStarting: model.live.isStarting || model.startsAt != nil)
                            } trailing: {
                                Text(model.live.caption(appName: model.name(ofApp:))).font(Theme.monoSmall).foregroundStyle(Theme.textTertiary)
                            }
                        }
                        TaskSight(prefix: "workflow.run")
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("workflow.run.session")
                }
            }
            .padding(.bottom, Theme.edgeFade)
        }
        .fadesAtEnd()
    }

    /// Stop while something runs, else the way out: this view has no other.
    @ViewBuilder private var controls: some View {
        if model.workflowProgress?.isRunning ?? model.isRunning {
            Button {
                model.stop()
            } label: {
                Label {
                    Text("Stop workflow")
                } icon: {
                    Image.decorative(.stop, size: Theme.iconStandard)
                }
            }
            .buttonStyle(SecondaryButtonStyle())
            .accessibilityIdentifier("workflow.run.stop")
        } else {
            Button("Done") { model.dismissWorkflowRun() }
                .buttonStyle(PrimaryButtonStyle())
                .accessibilityIdentifier("workflow.run.done")
        }
    }

    private func activityLine(_ now: WorkflowNow) -> some View {
        HStack(spacing: Theme.gapSmall) {
            StatusDot(color: now.status.color, pulsing: now.status.pulses)
            Text(now.text)
                .font(Theme.body)
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(Theme.gap)
        .card(radius: Theme.radiusElement)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("workflow.run.activity")
    }

    private func outcomeCard(_ outcome: WorkflowOutcome) -> some View {
        let status = TaskRecord.Status(outcome.status)
        return VStack(alignment: .leading, spacing: Theme.gapSmall) {
            HStack(spacing: Theme.gapSmall) {
                Image.decorative(status.icon, size: Theme.iconProminent)
                    .foregroundStyle(status == .cancelled ? Theme.textSoft : status.color)
                Text(outcome.status.title)
                    .font(Theme.rowTitle)
                    .foregroundStyle(Theme.textPrimary)
                    .accessibilityIdentifier("workflow.run.status")
            }
            Text(model.outcomeText(outcome.summary))
                .font(Theme.body)
                .foregroundStyle(Theme.textSoft)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("workflow.run.summary")
            Text("\(OwnerText.steps(Int(outcome.stepsRun))) ran. You find it again in Activity.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("workflow.run.outcome")
        .onAppear { announce("\(outcome.status.title). \(model.outcomeText(outcome.summary))") }
    }
}
