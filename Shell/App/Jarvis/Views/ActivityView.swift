import SwiftUI
import JarvisKit

/// Activity: learned flows, then past tasks grouped by day.
struct ActivityView: View {
    @EnvironmentObject private var model: AppModel
    /// The task being saved as a skill (the name prompt is up).
    @State private var promoting: TaskRecord?
    @State private var skillName = ""
    @State private var promoteMessage: (text: String, failed: Bool)?

    /// Every learned task is shown, not only the first ones.
    @State private var showsAllFlows = false
    /// Learned tasks shown at first: a few lines, so the past tasks are not far below.
    private static let firstFlows = 12

    var body: some View {
        // Read here and not in the rows, which are made later: this view then hears of a change.
        let promotable = model.promotableFlows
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
                        Text("Jarvis knows these by heart and does them faster")
                            .font(Theme.meta)
                            .foregroundStyle(Theme.textTertiary)
                            .padding(.horizontal, 4)
                        FlowChips(flows: showsAllFlows ? model.memory.flows : Array(model.memory.flows.prefix(Self.firstFlows)),
                                  names: model.learnedNames)
                        if !showsAllFlows, model.memory.flows.count > Self.firstFlows {
                            Button("Show all \(model.memory.flows.count)") { showsAllFlows = true }
                                .buttonStyle(SecondaryButtonStyle())
                                .accessibilityIdentifier("activity.flows.all")
                        }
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
                                                canPromote: row.record.isWorkflow != true && promotable[row.record.task] != nil) {
                                        skillName = row.record.task
                                        promoting = row.record
                                    }
                                    ForEach(row.sessions) { session in
                                        ActivityRow(record: session, canPromote: false, nested: true) {}
                                    }
                                }
                            }
                            .modifier(CardSlice(isFirst: slice.isFirst, isLast: slice.isLast))
                        }
                    }
                }
            }
            .padding(.horizontal, 20)
            .padding(.top, 24)
            .padding(.bottom, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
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
    var promote: () -> Void

    /// "Failed · Safari · 9 steps", with who asked and the skill when there is one.
    private var meta: String {
        var parts = [record.closedText ?? record.status.title]
        if record.isWorkflow == true {
            parts.append("Workflow, \(OwnerText.steps(record.steps)) ran")
        } else {
            if let app = record.apps.first { parts.append(model.name(ofApp: app)) }
            if let skill = record.skillName { parts.append("skill \(skill)") }
            parts.append(OwnerText.steps(OwnerText.stepsTaken(record.steps, succeeded: record.status == .success, modelCalls: record.modelCalls)))
            if record.status == .success && record.modelCalls == 0 && record.steps > 0 { parts.append("as learned") }
        }
        if let requester = record.requesterText { parts.append(requester) }
        if record.fromBackup == true { parts.append("from a backup") }
        return OwnerText.line(parts)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            summary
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
            StatusTile(status: record.status)
            TextAndTrailing {
                VStack(alignment: .leading, spacing: 3) {
                    Text(record.task).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                    Text(meta).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                    // Why it did not work out; what a task did is in its words already.
                    if record.status != .success, !record.summary.isEmpty {
                        Text(model.outcomeText(record.summary)).font(Theme.meta).foregroundStyle(Theme.textSoft).lineLimit(4)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
            } trailing: {
                Text(OwnerText.duration(ms: record.durationMs))
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
            }
        }
        .padding(.leading, nested ? Theme.gutter + 28 : Theme.gutter)
        .padding(.trailing, Theme.gutter)
        .padding(.vertical, 12)
        .frame(minHeight: 64)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("activity.row.\(record.id)")
    }
}
