import SwiftUI
import JarvisKit

/// Activity: learned flows, then past tasks grouped by day.
struct ActivityView: View {
    @EnvironmentObject private var model: AppModel
    /// The task being saved as a skill (the name prompt is up).
    @State private var promoting: TaskRecord?
    @State private var skillName = ""
    @State private var promoteMessage: (text: String, failed: Bool)?

    private var days: [(title: String, records: [TaskRecord])] {
        let calendar = Calendar.current
        var groups: [(String, [TaskRecord])] = []
        // A workflow's sessions are listed under its entry, not on their own.
        for record in model.history where !record.isWorkflowSession {
            let title: String
            if calendar.isDateInToday(record.finishedAt) {
                title = "Today"
            } else if calendar.isDateInYesterday(record.finishedAt) {
                title = "Yesterday"
            } else {
                title = record.finishedAt.formatted(date: .abbreviated, time: .omitted)
            }
            if let last = groups.indices.last, groups[last].0 == title {
                groups[last].1.append(record)
            } else {
                groups.append((title, [record]))
            }
        }
        return groups.map { (title: $0.0, records: $0.1) }
    }

    /// The sessions a workflow entry groups, in order.
    private func sessions(of record: TaskRecord) -> [TaskRecord] {
        (record.sessionIds ?? []).compactMap { id in model.history.first { $0.id == id } }
    }

    var body: some View {
        ScrollView {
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
                        FlowChips(flows: model.memory.flows)
                    }
                    .accessibilityElement(children: .contain)
                    .accessibilityIdentifier("activity.flows")
                }
                if model.history.isEmpty {
                    Text("No tasks yet. Every task shows up here when it is over: what came of it, and how long it took.")
                        .font(Theme.body)
                        .foregroundStyle(Theme.textSecondary)
                        .accessibilityIdentifier("activity.empty")
                }
                ForEach(days, id: \.title) { day in
                    VStack(alignment: .leading, spacing: 10) {
                        SectionLabel(text: day.title)
                        VStack(spacing: 0) {
                            ForEach(Array(day.records.enumerated()), id: \.element.id) { index, record in
                                if index > 0 { Divider().overlay(Theme.bezel).padding(.leading, 60) }
                                ActivityRow(record: record, canPromote: record.isWorkflow != true && model.promotableFlows[record.task] != nil) {
                                    skillName = record.task
                                    promoting = record
                                }
                                if record.isWorkflow == true {
                                    ForEach(sessions(of: record)) { session in
                                        ActivityRow(record: session, canPromote: false, nested: true) {}
                                    }
                                }
                            }
                        }
                        .card()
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

private struct FlowChips: View {
    var flows: [MemorySnapshot.LearnedFlow]

    var body: some View {
        FlowLayout(spacing: Theme.gapSmall) {
            ForEach(flows) { flow in
                Chip(text: flow.intentKey, icon: .replay)
                    .accessibilityLabel("Learned task: \(flow.intentKey), \(OwnerText.steps(flow.steps))")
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
            parts.append(OwnerText.steps(record.steps))
            if record.status == .success && record.modelCalls == 0 && record.steps > 0 { parts.append("learned") }
        }
        if let requester = record.requesterText { parts.append(requester) }
        if record.fromBackup == true { parts.append("from a backup") }
        return parts.joined(separator: " · ")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            summary
            if canPromote {
                Button(action: promote) {
                    Label {
                        Text("Save as skill")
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
