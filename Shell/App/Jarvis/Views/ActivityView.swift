import SwiftUI
import JarvisKit

/// Activity: learned flows, then past tasks grouped by day.
struct ActivityView: View {
    @EnvironmentObject private var model: AppModel
    /// The task being saved as a skill (the name prompt is up).
    @State private var promoting: TaskRecord?
    @State private var skillName = ""
    /// What came of saving a skill, or why something could not be deleted.
    @State private var promoteMessage: (text: String, failed: Bool)?
    /// The owner is asked whether to delete it.
    @State private var deleting: TaskRecord?
    @State private var confirmsDeleteAll = false

    /// The past task whose page is open, by its id.
    @State private var opened: TaskRecord.ID?

    /// Every learned task is shown, not only the first ones.
    @State private var showsAllFlows = false
    /// Learned tasks shown at first: a few lines, so the past tasks are not far below.
    private static let firstFlows = 12

    var body: some View {
        // Read here and not in the rows, which are made later: this view then hears of a change.
        let promotable = model.promotableFlows
        let known = model.memory.flows.filter { !$0.retired }
        return ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                ScreenTitle(title: "Activity", identifier: "activity.title")
                if let promoteMessage {
                    Label {
                        Text(promoteMessage.text).font(Theme.meta).fixedSize(horizontal: false, vertical: true)
                    } icon: {
                        Image.decorative(promoteMessage.failed ? .error : .success, size: Theme.iconStandard)
                    }
                    .foregroundStyle(promoteMessage.failed ? Theme.errorText : Theme.connected)
                    .padding(Theme.gap)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .card(fill: promoteMessage.failed ? Theme.errorFill : Theme.surface, radius: Theme.radiusElement)
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("activity.promoteResult")
                }
                if !model.memory.flows.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionLabel(text: "Learned tasks")
                        if !known.isEmpty {
                            Text("Jarvis knows these by heart and does them faster")
                                .font(Theme.meta)
                                .foregroundStyle(Theme.textTertiary)
                                .padding(.horizontal, 4)
                        }
                        FlowChips(flows: showsAllFlows ? known : Array(known.prefix(Self.firstFlows)), names: model.learnedNames)
                        if !showsAllFlows, known.count > Self.firstFlows {
                            Button("Show all \(known.count)") { showsAllFlows = true }
                                .buttonStyle(SecondaryButtonStyle())
                                .accessibilityIdentifier("activity.flows.all")
                        }
                        NavigationLink {
                            LearnedTasksView()
                        } label: {
                            NavRow(icon: .replay, title: "What Jarvis does", detail: "See the steps, or forget")
                        }
                        .buttonStyle(.plain)
                        .card()
                        .accessibilityIdentifier("activity.flows.list")
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("activity.flows")
                }
                if model.history.isEmpty {
                    EmptyCard(title: "No tasks yet",
                              text: "Every task shows up here when it is over: what came of it, and how long it took.",
                              identifier: "activity.empty")
                }
                // `ActivityList` was made when the history changed: nothing is looked up here.
                LongList(count: model.history.count) {
                    ForEach(model.activity.days) { day in
                        DayLabel(day: day)
                            .padding(.top, day.id == model.activity.days.first?.id ? 0 : 28)
                        ForEach(day.slices) { slice in
                            VStack(spacing: 0) {
                                ForEach(slice.rows) { row in
                                    if row.id != day.rows.first?.id { Divider().overlay(Theme.bezel).padding(.leading, 60) }
                                    ActivityRow(record: row.record,
                                                canPromote: row.record.isWorkflow != true && promotable[row.record.task] != nil,
                                                open: { opened = row.record.id }, delete: { deleting = row.record }) {
                                        skillName = row.record.task
                                        promoting = row.record
                                    }
                                    ForEach(row.sessions) { session in
                                        ActivityRow(record: session, canPromote: false, nested: true, open: { opened = session.id },
                                                    delete: { deleting = session }) {}
                                    }
                                }
                            }
                            .modifier(CardSlice(isFirst: slice.isFirst, isLast: slice.isLast))
                        }
                    }
                }
                if !model.history.isEmpty {
                    Button("Delete all past tasks") { confirmsDeleteAll = true }
                        .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
                        .accessibilityIdentifier("activity.deleteAll")
                }
            }
            .padding(.horizontal, 20)
            .padding(.top, 24)
            .padding(.bottom, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .alert("Delete this task?", isPresented: Binding(
            get: { deleting != nil },
            set: { if !$0 { deleting = nil } }
        ), presenting: deleting) { record in
            Button("Delete", role: .destructive) { delete(record) }
                .accessibilityIdentifier("activity.delete.confirm")
            Button("Cancel", role: .cancel) {}
        } message: { record in
            Text(record.deletionText)
        }
        .alert("Delete all past tasks?", isPresented: $confirmsDeleteAll) {
            Button("Delete all", role: .destructive) { delete(nil) }
                .accessibilityIdentifier("activity.deleteAll.confirm")
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(TaskRecord.deleteAllText)
        }
        .navigationDestination(item: $opened) { id in
            if let record = model.history.first(where: { $0.id == id }) {
                TaskRecordView(record: record) {
                    // The page first: without its task there is nothing on it.
                    opened = nil
                    delete(record)
                }
            }
        }
        .alert("Save as a skill", isPresented: Binding(
            get: { promoting != nil },
            set: { if !$0 { promoting = nil } }
        )) {
            TextField("Name", text: $skillName)
                .accessibilityIdentifier("activity.promote.name")
            Button("Cancel", role: .cancel) { promoting = nil }
            Button("Save") {
                guard let record = promoting else { return }
                let name = skillName
                promoting = nil
                Task {
                    switch await model.promote(record, name: name) {
                    case .success(let skill):
                        promoteMessage = ("Saved “\(skill.name)”. Say “\(skill.triggers.first ?? record.task)” on Ask to run it.", false)
                    case .failure(let error):
                        promoteMessage = (error.ownerText, true)
                    }
                }
            }
            .accessibilityIdentifier("activity.promote.save")
        } message: {
            Text("Jarvis has learned this task. As a skill it has a name, you find it in Skills, and the same words start it.")
        }
        .task { await model.refresh() }
        .refreshable { await model.refresh() }
    }

    /// One past task, or all of them.
    private func delete(_ record: TaskRecord?) {
        Task { promoteMessage = await model.deletePastTask(record).map { ($0, true) } }
    }
}

/// "Today" above the day's tasks. Looked at again every minute while it is on the screen, and
/// when Jarvis comes back: at midnight it is "Yesterday", and nothing else tells it.
private struct DayLabel: View {
    var day: ActivityList.Day

    var body: some View {
        TimelineView(.everyMinute) { context in
            SectionLabel(text: day.title(now: context.date))
        }
        .padding(.bottom, 10)
    }
}

/// One of the pieces a long card is made in: it looks like `card()`, rounded and closed only
/// where the card begins and ends.
private struct CardSlice: ViewModifier {
    var isFirst: Bool
    var isLast: Bool

    func body(content: Content) -> some View {
        let top = isFirst ? Theme.radiusCard : 0
        let bottom = isLast ? Theme.radiusCard : 0
        let shape = UnevenRoundedRectangle(topLeadingRadius: top, bottomLeadingRadius: bottom,
                                           bottomTrailingRadius: bottom, topTrailingRadius: top, style: .continuous)
        content
            .background(shape.fill(Theme.surface))
            .overlay {
                // Where the card goes on, its line would be drawn across: pushed out and cut off.
                shape.strokeBorder(Theme.bezel, lineWidth: Theme.bezelWidth)
                    .padding(.top, isFirst ? 0 : -Theme.bezelWidth)
                    .padding(.bottom, isLast ? 0 : -Theme.bezelWidth)
            }
            .clipped()
    }
}

private struct FlowChips: View {
    var flows: [MemorySnapshot.LearnedFlow]
    /// By a flow's id. Its key stands in until the names are worked out.
    var names: [String: String]

    var body: some View {
        FlowLayout(spacing: Theme.gapSmall) {
            ForEach(flows) { flow in
                let name = names[flow.id] ?? flow.intentKey
                Chip(text: name, icon: .replay)
                    .accessibilityLabel("Learned task: \(name), \(OwnerText.steps(flow.steps))")
            }
        }
        .padding(.horizontal, 2)
    }
}

private struct ActivityRow: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dynamicTypeSize) private var textSize
    var record: TaskRecord
    var canPromote: Bool
    var nested = false
    var open: () -> Void
    var delete: () -> Void
    var promote: () -> Void

    /// "Failed · Safari · 9 steps", with who asked and the skill when there is one.
    private var meta: String {
        var parts = [record.closedText ?? record.status.title]
        if record.isWorkflow == true {
            parts.append("Workflow")
        } else {
            if let app = record.apps.first { parts.append(model.name(ofApp: app)) }
            if let skill = record.skillName { parts.append("skill \(skill)") }
        }
        if let steps = record.stepsText { parts.append(steps) }
        if let requester = record.requesterText { parts.append(requester) }
        if record.fromBackup == true { parts.append("from a backup") }
        return OwnerText.line(parts)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button(action: open) { summary.contentShape(Rectangle()) }
                .buttonStyle(.plain)
                .contextMenu { Button("Delete", role: .destructive, action: delete) }
                .accessibilityHint("Shows all of it")
                .accessibilityAction(named: "Delete", delete)
                .accessibilityIdentifier("activity.row.\(record.id)")
            if canPromote {
                Button(action: promote) {
                    Label {
                        Text("Save as a skill")
                    } icon: {
                        Image.decorative(.skills, size: Theme.iconCompact)
                    }
                    .font(Theme.meta.weight(.semibold))
                    .foregroundStyle(Theme.textSoft)
                    .padding(.horizontal, 12)
                    .frame(minHeight: Theme.minTarget)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.leading, 60 - 12)
                .padding(.bottom, 4)
                .accessibilityIdentifier("activity.promote.\(record.id)")
            }
        }
    }

    private var summary: some View {
        HStack(alignment: textSize.isAccessibilitySize ? .top : .center, spacing: Theme.gap) {
            StatusTile(record: record)
            TextAndTrailing {
                VStack(alignment: .leading, spacing: 3) {
                    Text(record.title).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                    Text(meta).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                    // The answer, or why it did not work out. All of a long one is on its page.
                    if record.hasAnswer {
                        Text(model.outcomeText(record.summary)).font(Theme.meta).foregroundStyle(Theme.textSoft).lineLimit(3)
                    }
                }
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)
            } trailing: {
                if let took = record.tookText {
                    Text(took)
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textTertiary)
                }
            }
        }
        .padding(.leading, nested ? Theme.gutter + 28 : Theme.gutter)
        .padding(.trailing, Theme.gutter)
        .padding(.vertical, 12)
        .frame(minHeight: 64)
    }
}

/// One past task, to read again: what was asked, how it ended, all that Jarvis answered, and what
/// it did.
private struct TaskRecordView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dynamicTypeSize) private var textSize
    var record: TaskRecord
    var delete: () -> Void
    @State private var confirmsDelete = false
    /// What Jarvis did; `nil` when it is not kept.
    @State private var log: [RunLog.Line]?
    /// `log` has been looked for.
    @State private var hasRead = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.gutter) {
                VStack(alignment: .leading, spacing: Theme.gapSmall) {
                    Text(record.title)
                        .font(Theme.question)
                        .foregroundStyle(Theme.textPrimary)
                        .accessibilityAddTraits(.isHeader)
                        .accessibilityIdentifier("activity.record.task")
                    if let note = record.titleNote {
                        Text(note).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
                VStack(alignment: .leading, spacing: Theme.gapSmall) {
                    HStack(spacing: Theme.gapSmall) {
                        Image.decorative(record.icon, size: Theme.iconProminent)
                            .foregroundStyle(record.status == .cancelled ? Theme.textSoft : record.status.color)
                        Text(record.closedText ?? record.status.title).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                    }
                    if record.hasAnswer {
                        Text(model.outcomeText(record.summary))
                            .font(Theme.body)
                            .foregroundStyle(Theme.textSoft)
                            .textSelection(.enabled)
                            .fixedSize(horizontal: false, vertical: true)
                            .accessibilityIdentifier("activity.record.answer")
                    }
                }
                .padding(Theme.gutter)
                .frame(maxWidth: .infinity, alignment: .leading)
                .card()
                let facts = record.facts(appName: model.name(ofApp:))
                VStack(spacing: 0) {
                    ForEach(facts) { fact in
                        if fact != facts.first { Divider().overlay(Theme.bezel) }
                        TextAndTrailing {
                            Text(fact.name).font(Theme.body).foregroundStyle(Theme.textSecondary)
                        } trailing: {
                            Text(fact.value).font(Theme.body).foregroundStyle(Theme.textPrimary)
                                .multilineTextAlignment(textSize.isAccessibilitySize ? .leading : .trailing)
                        }
                        .padding(.horizontal, Theme.gutter)
                        .padding(.vertical, 10)
                        .frame(minHeight: Theme.minTarget)
                        .accessibilityElement(children: .combine)
                    }
                }
                .card()
                // A workflow's tasks have pages of their own. A task that took no step has none to list.
                if hasRead, record.isWorkflow != true, log != nil || record.stepsText != nil {
                    RunLogSection(lines: log ?? [])
                }
                Button("Delete this task") { confirmsDelete = true }
                    .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
                    .accessibilityIdentifier("activity.record.delete")
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .alert("Delete this task?", isPresented: $confirmsDelete) {
            Button("Delete", role: .destructive, action: delete)
                .accessibilityIdentifier("activity.record.delete.confirm")
            Button("Cancel", role: .cancel) {}
        } message: {
            Text(record.deletionText)
        }
        .task(id: record.id) {
            log = await model.log(of: record)
            hasRead = true
        }
    }
}

/// What Jarvis did in a past task: its steps as in the run view, its questions with their answers.
private struct RunLogSection: View {
    var lines: [RunLog.Line]
    /// See `StepTimeline.middle`.
    @ScaledMetric(relativeTo: .subheadline) private var middle: CGFloat = 5

    /// The steps as a file for the share sheet; it goes with this page.
    @State private var file: URL?

    private static let kept = "The steps of the last \(RunLogStore.capacity) tasks stay on this phone. "
        + "What was typed or answered is not kept, only how long it was."
    private static let costs = " Under a step: how long the model took for it, and what it read and wrote in tokens, its pieces of words."
    private static let notKept = "The steps of this task are not there: Jarvis keeps those of the last \(RunLogStore.capacity) tasks, "
        + "on the phone that did them."

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            SectionLabel(text: "What Jarvis did")
            if !lines.isEmpty {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(Array(lines.enumerated()), id: \.offset) { number, line in
                        row(line).accessibilityIdentifier("activity.record.line.\(number)")
                    }
                }
                .padding(.horizontal, Theme.gutter)
                .padding(.vertical, Theme.gapSmall)
                .frame(maxWidth: .infinity, alignment: .leading)
                .card()
            }
            Text(lines.isEmpty ? Self.notKept : Self.kept + (lines.contains { $0.cost != nil } ? Self.costs : ""))
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
                .padding(.horizontal, 4)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("activity.record.kept")
            if let file {
                ShareLink(item: file) { Text("Share these steps") }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityHint("As a text file, without the task's words and its answer.")
                    .accessibilityIdentifier("activity.record.share")
            }
        }
        .task(id: lines) { file = lines.isEmpty ? nil : try? RunLogFile.share(lines) }
        .onDisappear { RunLogFile.removeShared() }
    }

    private func row(_ line: RunLog.Line) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: Theme.gap) {
            Image.decorative(line.failed ? .error : line.kind == .question ? .askOwner : .check, size: Theme.iconStandard)
                .foregroundStyle(line.failed ? Theme.errorText : line.kind == .question ? Theme.textSecondary : Theme.textPrimary)
                .frame(minWidth: 20, minHeight: 20)
                .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + middle }
            VStack(alignment: .leading, spacing: 2) {
                Text(line.text).font(Theme.body).foregroundStyle(Theme.textSoft)
                if let note = line.note { Text(note).font(Theme.meta).foregroundStyle(Theme.textSecondary) }
                if let cost = line.cost { Text(cost.words).font(Theme.monoSmall).foregroundStyle(Theme.textTertiary) }
            }
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.vertical, 4)
        .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(line.text)
        // The mark in words: a step without a note is done.
        .accessibilityValue([line.note ?? "Done", line.cost?.words].compactMap { $0 }.joined(separator: ". "))
    }
}
