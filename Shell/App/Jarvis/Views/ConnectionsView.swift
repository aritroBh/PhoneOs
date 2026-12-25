import SwiftUI
import JarvisKit

/// Connections: what Jarvis can do without the screen (calendar, reminders, contacts, alarms,
/// music, the place, the device) and the owner's Shortcuts. All of it is off until the owner
/// turns it on, and only then iOS asks. Pushed from Control and from Apps.
struct ConnectionsView: View {
    @EnvironmentObject private var model: AppModel
    @State private var editing: ListedShortcut?

    private var listed: [ListedShortcut] { model.settings.connections.shortcuts }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "Connections",
                            subtitle: "With these Jarvis needs one step where the screen takes many. All of them are off until you turn them on, and iOS asks you then.",
                            identifier: "connections.title")
                UnsavedRulesNote()
                VStack(alignment: .leading, spacing: 10) {
                    SectionLabel(text: "On this iPhone")
                    ForEach(ConnectionGroup.allCases.filter { $0 != .shortcuts }) { ConnectionCard(group: $0) }
                }
                VStack(alignment: .leading, spacing: 10) {
                    SectionLabel(text: "Your Shortcuts")
                    ConnectionCard(group: .shortcuts)
                    list
                }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        // When it appears, and when the owner comes back from Settings.
        .task(id: model.appIsActive) { if model.appIsActive { await model.readConnections() } }
        .sheet(item: $editing) { shortcut in
            ShortcutEditorView(initial: shortcut)
                .runBehindSheet()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
    }

    /// "Shortcuts Jarvis may run".
    private var list: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !listed.isEmpty {
                VStack(spacing: 0) {
                    ForEach(Array(listed.enumerated()), id: \.element.id) { index, shortcut in
                        if index > 0 { RowDivider() }
                        Button { editing = shortcut } label: { ShortcutRow(shortcut: shortcut) }
                            .buttonStyle(.plain)
                            .accessibilityHint("Change it, test it or take it off the list")
                            .accessibilityIdentifier("connections.shortcut.\(index)")
                    }
                }
                .card()
            }
            Button("Add a Shortcut") { editing = ListedShortcut(name: "") }
                .buttonStyle(SecondaryButtonStyle())
                .accessibilityIdentifier("connections.addShortcut")
            Text(listed.isEmpty
                 ? "Jarvis can run no Shortcut yet. Add the ones it may run; it cannot see or start any other."
                 : "Jarvis can run these and cannot see or start any other.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 4)
        }
    }
}

extension ConnectionGroup {
    var icon: JarvisIcon {
        switch self {
        case .calendar: .calendar
        case .reminders: .reminders
        case .contacts: .contacts
        case .alarms: .alarm
        case .music: .music
        case .location: .location
        case .device: .battery
        case .shortcuts: .shortcut
        }
    }
}

/// One group: its switch, what Jarvis can do with it, and what stands in the way.
private struct ConnectionCard: View {
    @EnvironmentObject private var model: AppModel
    var group: ConnectionGroup

    private var isAsking: Bool { model.connections.asking.contains(group) }

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            Toggle(isOn: Binding(
                // Already on while iOS asks: the switch does not jump back under the finger.
                get: { model.settings.connections.isOn(group) || isAsking },
                set: { model.setConnection(group, on: $0) }
            )) {
                HStack(spacing: Theme.gap) {
                    // The titles begin at one line, whatever the icons measure.
                    Image.decorative(group.icon, size: Theme.iconStandard)
                        .foregroundStyle(Theme.textSecondary)
                        .frame(minWidth: Theme.iconColumn)
                    Text(group.title).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                }
            }
            .tint(Theme.connected)
            .frame(minHeight: Theme.minTarget)
            .disabled(isAsking)
            .accessibilityIdentifier("connections.\(group.rawValue)")
            Text(group.abilities.map { "\($0)." }.joined(separator: " "))
                .font(Theme.meta)
                .foregroundStyle(Theme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
            if let note = group.note {
                Text(note)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let notice = model.connectionNotice(group) {
                NoticeLine(group: group, notice: notice)
            } else if let permission = model.connections.permissions[group] {
                Text(isAsking ? "iOS is asking you." : permission.words)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textTertiary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("connections.\(group.rawValue).permission")
            }
            if group == .alarms, !model.connections.alarms.isEmpty { AlarmList() }
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, Theme.gap)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }
}

/// What iOS allows, when that is not what the switch says, and the way to change it.
private struct NoticeLine: View {
    @EnvironmentObject private var model: AppModel
    var group: ConnectionGroup
    var notice: ConnectionNotice

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            Label {
                Text(notice.words).font(Theme.meta).fixedSize(horizontal: false, vertical: true)
            } icon: {
                Image.decorative(notice.stops ? .warningOutline : .info, size: Theme.iconCompact)
            }
            .foregroundStyle(notice.stops ? Theme.warning : Theme.textSoft)
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("connections.\(group.rawValue).notice")
            switch notice.help {
            case .settings:
                Button("Open Settings") { model.openPhoneSettings() }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("connections.\(group.rawValue).settings")
            case .askAgain:
                Button("Let iOS ask again") { model.setConnection(group, on: true) }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("connections.\(group.rawValue).askAgain")
            case nil:
                EmptyView()
            }
        }
        .padding(.top, 4)
    }
}

/// The alarms and timers Jarvis set. They ring whether the switch is on or not, and the Clock app
/// does not show them: here the owner can cancel them without a task.
private struct AlarmList: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(model.connections.alarms.enumerated()), id: \.element.id) { index, alarm in
                Divider().overlay(Theme.bezel)
                TextAndTrailing {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(title(alarm)).font(Theme.body).foregroundStyle(Theme.textPrimary)
                        Text(when(alarm)).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                    }
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("connections.alarm.\(index)")
                } trailing: {
                    Button { model.cancelAlarm(alarm.id) } label: {
                        Text("Cancel")
                            .font(Theme.meta.weight(.semibold))
                            .foregroundStyle(Theme.errorText)
                            .frame(minWidth: Theme.minTarget, minHeight: Theme.minTarget)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Cancel \(title(alarm))")
                    .accessibilityIdentifier("connections.alarm.\(index).cancel")
                }
                .padding(.vertical, 4)
            }
            if let problem = model.connections.alarmProblem { InlineError(text: problem, identifier: "connections.alarm.error") }
        }
        .padding(.top, 4)
    }

    private func title(_ alarm: SetAlarm) -> String { alarm.title ?? "An alarm without a name" }

    private func when(_ alarm: SetAlarm) -> String {
        guard let next = alarm.next else { return "Jarvis no longer knows when it rings" }
        let time = next.formatted(date: .omitted, time: .shortened)
        if let days = alarm.days { return "Rings \(days) at \(time)" }
        return "\(alarm.isTimer ? "Timer, rings" : "Rings") on \(next.formatted(.dateTime.weekday(.wide).day().month(.wide))) at \(time)"
    }
}

/// A Shortcut of the list: its name, what it does, and when Jarvis asks.
private struct ShortcutRow: View {
    var shortcut: ListedShortcut

    private var facts: String {
        [shortcut.asksEveryTime ? "Asks every time" : "Asks the first time", shortcut.takesText ? "takes text" : nil]
            .compactMap(\.self).joined(separator: ", ")
    }

    var body: some View {
        HStack(spacing: Theme.gap) {
            Image.decorative(.shortcut, size: Theme.iconStandard)
                .foregroundStyle(Theme.textSoft)
                .frame(width: Theme.rowTile, height: Theme.rowTile)
                .modifier(Bezeled(fill: Theme.raisedHigh, radius: Theme.radiusElement))
            VStack(alignment: .leading, spacing: 2) {
                Text(shortcut.name).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                if !shortcut.purpose.isEmpty {
                    Text(shortcut.purpose).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                }
                Text(facts).font(Theme.meta).foregroundStyle(Theme.textTertiary)
            }
            .multilineTextAlignment(.leading)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
            Image.decorative(.chevronRight, size: Theme.iconCompact).foregroundStyle(Theme.textTertiary)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(minHeight: 60)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// The form of one Shortcut: a new one, or one of the list.
private struct ShortcutEditorView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var draft: ListedShortcut
    /// What the form opened with: as long as nothing was changed, a swipe closes it.
    @State private var initial: ListedShortcut
    @State private var problem: ListedShortcut.Problem?
    /// How often Save was refused: each time the form shows where.
    @State private var refusals = 0
    @State private var testText = ""
    @State private var isTesting = false
    @State private var testResult: ShortcutTest?
    @State private var confirmingRemoval = false
    /// Save was touched. The form closes once the Shortcut counts: iOS may ask first whether it is
    /// the owner, and after a no everything that was typed is still there.
    @State private var isSaving = false

    init(initial: ListedShortcut) {
        _draft = State(initialValue: initial)
        _initial = State(initialValue: initial)
    }

    private var isListed: Bool { model.settings.connections.shortcuts.contains { $0.id == draft.id } }

    var body: some View {
        NavigationStack {
            EditorPage(refusals: refusals, problem: problem?.description) {
                EditorSection(title: "Name") {
                    EditorField(label: "Name", placeholder: "Log water", text: $draft.name, identifier: "shortcut.edit.name")
                    footnote("Exactly as in the Shortcuts app, with every space and capital letter.")
                    if let problem, problem != .purposeTooLong { InlineError(text: problem.description, identifier: "shortcut.edit.error") }
                }
                EditorSection(title: "What it does") {
                    EditorField(label: "What it does", placeholder: "Adds a glass of water to the health log", text: $draft.purpose,
                                identifier: "shortcut.edit.purpose")
                    footnote("Jarvis reads this to know when it fits.")
                    if problem == .purposeTooLong {
                        InlineError(text: ListedShortcut.Problem.purposeTooLong.description, identifier: "shortcut.edit.error")
                    }
                }
                VStack(spacing: 0) {
                    option("It works with a text", "Jarvis hands it a text from your request, for example what to note down.",
                           isOn: $draft.takesText, identifier: "shortcut.edit.takesText")
                    Divider().overlay(Theme.bezel)
                    option("Ask me every time", "When this is off, Jarvis asks only the first time, and when the text did not come from you. A task started by voice or from another device always asks.",
                           isOn: $draft.asksEveryTime, identifier: "shortcut.edit.asks")
                }
                .card()
                test
                if isListed {
                    Button("Take it off the list") { confirmingRemoval = true }
                        .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
                        .accessibilityIdentifier("shortcut.edit.remove")
                }
            }
            .screenBackground()
            .navigationTitle(isListed ? "Shortcut" : "New Shortcut")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .accessibilityIdentifier("shortcut.edit.cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") { save() }
                        .accessibilityIdentifier("shortcut.edit.save")
                }
            }
            .alert("Take it off the list?", isPresented: $confirmingRemoval) {
                Button("Take off the list", role: .destructive) {
                    model.removeShortcut(draft.id)
                    dismiss()
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Jarvis can no longer run it. In the Shortcuts app it stays as it is.")
            }
        }
        .presentationBackground(Theme.ground)
        .interactiveDismissDisabled(draft != initial)
        // Once Save was refused, the form says what is wrong with it now, until nothing is.
        .onChange(of: draft) { _, changed in
            isSaving = false
            if problem != nil { problem = model.settings.connections.problem(with: changed) }
        }
        .onChange(of: isSaving && model.settings.connections.lists(draft)) { _, isSaved in if isSaved { dismiss() } }
        .saysRefusedChanges()
    }

    private func footnote(_ text: String) -> some View {
        Text(text)
            .font(Theme.meta)
            .foregroundStyle(Theme.textTertiary)
            .fixedSize(horizontal: false, vertical: true)
    }

    private func option(_ title: String, _ detail: String, isOn: Binding<Bool>, identifier: String) -> some View {
        Toggle(isOn: isOn) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(Theme.body).foregroundStyle(Theme.textPrimary)
                Text(detail).font(Theme.meta).foregroundStyle(Theme.textSecondary).fixedSize(horizontal: false, vertical: true)
            }
        }
        .tint(Theme.connected)
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, 10)
        .accessibilityIdentifier(identifier)
    }

    // MARK: Run once to test

    private var test: some View {
        EditorSection(title: "Try it") {
            if draft.takesText {
                EditorField(label: "Text for the test", placeholder: "A text to try it with", text: $testText, identifier: "shortcut.test.text")
            }
            Button("Run once to test") { runTest() }
                .buttonStyle(SecondaryButtonStyle())
                .disabled(isTesting || model.isRunning || draft.problem != nil)
                .accessibilityIdentifier("shortcut.test")
            if isTesting {
                HStack(spacing: Theme.gapSmall) {
                    ProgressView().controlSize(.small).tint(Theme.textSoft)
                    Text("Waiting for its answer").font(Theme.meta).foregroundStyle(Theme.textSecondary)
                }
                .accessibilityElement(children: .combine)
            } else if let testResult {
                Label {
                    Text(testResult.words).font(Theme.meta).fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image.decorative(testResult.worked ? .success : .warningOutline, size: Theme.iconCompact)
                }
                .foregroundStyle(testResult.worked ? Theme.textPrimary : Theme.warning)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("shortcut.test.result")
            }
            footnote("This opens Shortcuts and runs it for real, once. Jarvis comes back when it ends.")
        }
    }

    private func runTest() {
        // The result stands under the button, where the keyboard would lie over it.
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        isTesting = true
        testResult = nil
        let shortcut = draft
        Task {
            let ending = await model.runShortcutOnce(shortcut, text: testText)
            isTesting = false
            testResult = ShortcutTest(ending)
            if let testResult { announce(testResult.words) }
        }
    }

    private func save() {
        problem = model.saveShortcut(draft)
        isSaving = problem == nil
        if problem != nil { refusals += 1 }
    }
}
