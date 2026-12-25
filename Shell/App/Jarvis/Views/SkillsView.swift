import SwiftUI
import JarvisCore
import JarvisKit

/// Skills: search, a kind filter, the load-issue banner, one card per skill.
struct SkillsView: View {
    enum Filter: String, CaseIterable, Identifiable {
        case all, learned, written, builtIn

        var id: String { rawValue }

        var title: String {
            switch self {
            case .all: "All"
            case .learned: "Learned"
            case .written: "Written"
            case .builtIn: "Built in"
            }
        }

        func includes(_ kind: SkillKind) -> Bool {
            switch self {
            case .all: true
            case .learned: kind == .learned
            case .written: kind == .written
            case .builtIn: kind == .builtIn
            }
        }
    }

    @EnvironmentObject private var model: AppModel
    @State private var search = ""
    @State private var filter: Filter = .all
    @State private var editing: SkillDraft?

    private var shown: [Skill] {
        let query = search.trimmingCharacters(in: .whitespaces).lowercased()
        return model.skillList.filter { skill in
            filter.includes(skill.kind) && (query.isEmpty
                || skill.name.lowercased().contains(query)
                || skill.summary.lowercased().contains(query)
                || skill.triggers.contains { $0.lowercased().contains(query) })
        }
    }

    var body: some View {
        // Searched once for a drawing.
        let shown = shown
        return NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Theme.gap) {
                    HStack {
                        Text("Skills")
                            .font(Theme.largeTitle)
                            .tracking(Theme.largeTitleTracking)
                            .foregroundStyle(Theme.textPrimary)
                            .accessibilityAddTraits(.isHeader)
                            .accessibilityIdentifier("skills.title")
                        Spacer()
                        Button {
                            editing = SkillDraft()
                        } label: {
                            RoundIconLabel(icon: .plus, size: Theme.iconProminent)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("New skill")
                        .accessibilityIdentifier("skills.new")
                    }
                    .padding(.bottom, 4)

                    if !model.skillIssues.isEmpty {
                        LoadIssuesBanner(issues: model.skillIssues)
                    }

                    searchField
                    filterBar

                    if shown.isEmpty {
                        emptyState
                    }
                    LongList(count: shown.count, spacing: Theme.gap) {
                        ForEach(shown, id: \.id) { skill in
                            NavigationLink {
                                SkillDetailView(skillID: skill.id)
                            } label: {
                                SkillCard(skill: skill)
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("skills.row.\(skill.id)")
                        }
                    }
                }
                .padding(.horizontal, Theme.gutter)
                .padding(.top, 24)
                .padding(.bottom, 24)
            }
            .screenBackground()
            .toolbar(.hidden, for: .navigationBar)
            .onAppear { model.refreshSkills() }
        }
        .sheet(item: Binding(
            get: { editing.map { EditingDraft(draft: $0) } },
            set: { editing = $0?.draft }
        )) { item in
            SkillEditorView(initial: item.draft)
                .runBehindSheet()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
    }

    private var searchField: some View {
        HStack(spacing: 10) {
            Image.decorative(.search, size: Theme.iconStandard)
                .foregroundStyle(Theme.textTertiary)
            TextField("", text: $search, prompt: Text("Search skills").foregroundColor(Theme.textTertiary))
                .font(Theme.field)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled(true)
                .accessibilityLabel("Search skills")
                .accessibilityIdentifier("skills.search")
        }
        .fieldBox(radius: Theme.radiusField)
    }

    private var filterBar: some View {
        // Lines of chips, not a strip that scrolls sideways: every filter is in sight.
        FlowLayout(spacing: Theme.gapSmall) {
            ForEach(Filter.allCases) { option in
                ChoiceChip(title: option.title, selected: filter == option, identifier: "skills.filter.\(option.rawValue)") {
                    withMotion(Theme.fast) { filter = option }
                }
            }
        }
    }

    @ViewBuilder private var emptyState: some View {
        if model.skillList.isEmpty {
            EmptyCard(title: "No skills yet",
                      text: "A skill is a task you give a name, so you can start it again with a few words. Make one with +, or save a finished task as a skill in Activity.",
                      identifier: "skills.empty")
        } else {
            EmptyCard(title: "No skill found", text: search.isEmpty ? "There is no skill of this kind yet." : "Try other words, or All.",
                      identifier: "skills.empty")
        }
    }
}

/// `SkillDraft` is not `Identifiable` (a new one has no id); the sheet needs an identity.
private struct EditingDraft: Identifiable {
    var draft: SkillDraft
    var id: String { draft.id ?? "new" }
}

/// What the core reported when it loaded the skills file. Damaged entries are kept.
struct LoadIssuesBanner: View {
    var issues: [String]
    /// What was loaded ("skills", "workflows"); also the identifier prefix.
    var what = "skills"
    /// The file's own words for what is wrong: for whoever helps, not for a first look.
    @State private var showsDetails = false

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            HStack(spacing: Theme.gapSmall) {
                Image.decorative(.warning, size: Theme.iconStandard)
                    .foregroundStyle(Theme.warning)
                Text(issues.count == 1 ? "1 problem reading your \(what)" : "\(issues.count) problems reading your \(what)")
                    .font(Theme.rowTitle)
                    .foregroundStyle(Theme.textPrimary)
                    .accessibilityIdentifier("\(what).issues.title")
            }
            Text("What could not be read is kept as it is. Nothing was deleted.")
                .font(Theme.meta)
                .foregroundStyle(Theme.textSoft)
                .fixedSize(horizontal: false, vertical: true)
            Button {
                withMotion(Theme.fast) { showsDetails.toggle() }
            } label: {
                HStack(spacing: Theme.gapSmall) {
                    Text("Details")
                    Image.decorative(showsDetails ? .chevronDown : .chevronRight, size: Theme.iconCompact)
                }
                .font(Theme.meta.weight(.semibold))
                .foregroundStyle(Theme.textPrimary)
                .frame(maxWidth: .infinity, minHeight: Theme.minTarget, alignment: .leading)
                .contentShape([.interaction, .accessibility], Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityValue(showsDetails ? "open" : "closed")
            .accessibilityIdentifier("\(what).issues.details")
            if showsDetails {
                ForEach(Array(issues.enumerated()), id: \.offset) { index, issue in
                    Text(issue)
                        .font(Theme.monoSmall)
                        .foregroundStyle(Theme.textSoft)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("\(what).issue.\(index)")
                }
            }
        }
        .padding(Theme.gutter)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card(fill: Theme.warningFill)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("\(what).issues")
    }
}

/// A red message next to a field: what is wrong and what to do.
struct InlineError: View {
    var text: String
    var identifier: String

    /// What a form finds its one message by (`EditorPage`).
    static let scrollID = "inline.error"

    var body: some View {
        Label {
            Text(text).font(Theme.meta).fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image.decorative(.error, size: Theme.iconCompact)
        }
        .foregroundStyle(Theme.errorText)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(identifier)
        .id(Self.scrollID)
    }
}

extension SkillKind {
    var title: String {
        switch self {
        case .learned: "Learned"
        case .written: "Written"
        case .builtIn: "Built in"
        }
    }

    var origin: String {
        switch self {
        case .learned: "Learned from a task"
        case .written: "Written by you"
        case .builtIn: "Comes with Jarvis"
        }
    }

    var icon: JarvisIcon {
        switch self {
        case .learned: .replay
        case .written: .edit
        case .builtIn: .builtIn
        }
    }
}

/// The kind's icon on a raised tile.
struct SkillKindTile: View {
    var kind: SkillKind
    var size: CGFloat = Theme.skillTile

    var body: some View {
        Image.decorative(kind.icon, size: Theme.iconProminent)
            .foregroundStyle(Theme.textSoft)
            .frame(width: size, height: size)
            .modifier(Bezeled(fill: Theme.raisedHigh, radius: Theme.radiusElement + 2))
    }
}

/// A skill in the list: kind tile, name, kind chip, its first phrase, the apps it works in.
private struct SkillCard: View {
    var skill: Skill
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gap) {
            AdaptiveStack {
                SkillKindTile(kind: skill.kind)
                Text(skill.name)
                    .font(Theme.skillTitle)
                    .foregroundStyle(skill.enabled ? Theme.textPrimary : Theme.textTertiary)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                FlowLayout(spacing: 6) {
                    if !skill.enabled {
                        Chip(text: "Off", foreground: Theme.textSoft, fill: Theme.raised)
                    }
                    // The tile has the kind's icon already.
                    Chip(text: skill.kind.title, foreground: Theme.textSoft, fill: Theme.raisedHigh)
                }
                .fixedSize(horizontal: !textSize.isAccessibilitySize, vertical: true)
            }
            AdaptiveStack(spacing: 10) {
                Text(skill.triggers.first.map { "“\($0)”" } ?? "Starts with Run now only")
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSecondary)
                    .lineLimit(textSize.isAccessibilitySize ? nil : 1)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                AppTiles(bundleIds: skill.apps)
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// Up to three small tiles with an app's first letter (no app icons are available to the
/// app; letters keep the row honest).
struct AppTiles: View {
    @EnvironmentObject private var model: AppModel
    var bundleIds: [String]

    var body: some View {
        if !bundleIds.isEmpty {
            HStack(spacing: 4) {
                ForEach(Array(bundleIds.prefix(3)), id: \.self) { id in
                    tile(model.name(ofApp: id))
                }
                if bundleIds.count > 3 {
                    Text("+\(bundleIds.count - 3)").font(Theme.monoSmall).foregroundStyle(Theme.textSecondary)
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Works in \(names)")
        }
    }

    private var names: String { bundleIds.map { model.name(ofApp: $0) }.joined(separator: ", ") }

    private func tile(_ name: String) -> some View {
        Text(name.prefix(1).uppercased())
            .font(Theme.monoSmall.weight(.semibold))
            .foregroundStyle(Theme.textSecondary)
            .padding(3)
            .frame(minWidth: Theme.appMiniTile, minHeight: Theme.appMiniTile)
            .modifier(Bezeled(fill: Theme.well, radius: Theme.radiusSmallTile))
    }
}

// MARK: - Detail

/// One skill: the phrases, what Jarvis does, the guardrails; on/off, Run now, Edit, Delete.
struct SkillDetailView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    var skillID: String
    @State private var confirmingDelete = false
    @State private var error: String?
    @State private var editing: SkillDraft?

    private var skill: Skill? { model.skillList.first { $0.id == skillID } }

    var body: some View {
        Group {
            if let skill {
                content(skill)
            } else {
                Text("This skill is gone.")
                    .font(Theme.body)
                    .foregroundStyle(Theme.textSecondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if let skill, skill.kind == .written {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Edit") { editing = SkillDraft(skill: skill) }
                        .accessibilityIdentifier("skill.detail.edit")
                }
            }
        }
        .sheet(item: Binding(
            get: { editing.map { EditingDraft(draft: $0) } },
            set: { editing = $0?.draft }
        )) { item in
            SkillEditorView(initial: item.draft)
                .runBehindSheet()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
        // An alert, not a dialog: iOS hangs a dialog beside its button, without Cancel, and cuts
        // its text off when the text is large.
        .alert("Delete this skill?", isPresented: $confirmingDelete) {
            Button("Delete", role: .destructive) {
                Task {
                    error = await model.deleteSkill(id: skillID)
                    if error == nil { dismiss() }
                }
            }
            .accessibilityIdentifier("skill.detail.confirmDelete")
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Jarvis forgets its phrases and how to do it. Tasks you ran with it stay in Activity.")
        }
    }

    private func content(_ skill: Skill) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Theme.gutter) {
                AdaptiveStack(spacing: 14) {
                    Image.decorative(skill.kind.icon, size: Theme.iconDisplay)
                        .foregroundStyle(Theme.textPrimary)
                        .frame(width: Theme.heroTile, height: Theme.heroTile)
                        .modifier(Bezeled(fill: Theme.raised, radius: Theme.radiusButton, stroke: Theme.controlBezel))
                    VStack(alignment: .leading, spacing: 4) {
                        Text(skill.name)
                            .font(Theme.detailTitle)
                            .tracking(Theme.detailTitleTracking)
                            .foregroundStyle(Theme.textPrimary)
                            .accessibilityAddTraits(.isHeader)
                            .accessibilityIdentifier("skill.detail.name")
                        Text(originLine(skill)).font(Theme.meta).foregroundStyle(Theme.textSecondary)
                    }
                }
                .padding(.horizontal, 4)

                VStack(alignment: .leading, spacing: Theme.gapSmall) {
                    SectionLabel(text: "Say")
                    if skill.triggers.isEmpty {
                        Text("There is no phrase: start it with Run now.").font(Theme.meta).foregroundStyle(Theme.textTertiary)
                            .padding(.horizontal, 4)
                    }
                    FlowLayout(spacing: Theme.gapSmall) {
                        ForEach(Array(skill.triggers.enumerated()), id: \.offset) { index, trigger in
                            HStack(spacing: Theme.gapSmall) {
                                Image.decorative(.phrase, size: Theme.iconCompact).foregroundStyle(Theme.textTertiary)
                                Text(trigger).font(Theme.meta).foregroundStyle(Theme.textPrimary)
                            }
                            .padding(.leading, 12)
                            .padding(.trailing, 14)
                            .padding(.vertical, 6)
                            .frame(minHeight: Theme.filterHeight)
                            .modifier(Bezeled(fill: Theme.surface, radius: Theme.radiusChip))
                            .accessibilityElement(children: .combine)
                            .accessibilityIdentifier("skill.detail.trigger.\(index)")
                        }
                    }
                }

                VStack(alignment: .leading, spacing: Theme.gapSmall) {
                    SectionLabel(text: "What Jarvis does")
                    VStack(alignment: .leading, spacing: 6) {
                        if !skill.summary.isEmpty {
                            Text(skill.summary).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                        }
                        Text(skill.instructions.isEmpty
                             ? "Nothing is written here: Jarvis works it out from your words."
                             : skill.instructions)
                            .font(Theme.body)
                            .foregroundStyle(skill.instructions.isEmpty ? Theme.textTertiary : Theme.textSoft)
                            .fixedSize(horizontal: false, vertical: true)
                            .accessibilityIdentifier("skill.detail.instructions")
                        if skill.kind == .learned && !skill.flowKeys.isEmpty {
                            Label {
                                Text("Jarvis repeats the steps it learned while the screens look the same, and finds its own way when they do not.")
                            } icon: {
                                Image.decorative(.replay, size: Theme.iconCompact)
                            }
                            .font(Theme.meta)
                            .foregroundStyle(Theme.textSecondary)
                        }
                    }
                    .padding(Theme.gutter)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .card()
                }

                VStack(alignment: .leading, spacing: Theme.gapSmall) {
                    SectionLabel(text: "Limits")
                    VStack(spacing: 0) {
                        GuardrailRow(title: skill.confineToApps ? "Stays inside" : "Works in",
                                     value: appsLine(skill), identifier: "skill.detail.apps")
                        Divider().overlay(Theme.bezel)
                        GuardrailRow(title: "App actions", value: toolsLine(skill), identifier: "skill.detail.tools")
                        Divider().overlay(Theme.bezel)
                        GuardrailRow(title: "Your rules", value: "Always apply", identifier: "skill.detail.rules")
                    }
                    .card()
                }

                VStack(spacing: 0) {
                    Toggle(isOn: Binding(
                        get: { skill.enabled },
                        set: { on in error = model.setSkillEnabled(on, id: skill.id) }
                    )) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Use this skill").font(Theme.body).foregroundStyle(Theme.textPrimary)
                            Text("When you switch it off, Jarvis forgets the way it learned for it.")
                                .font(Theme.meta)
                                .foregroundStyle(Theme.textSecondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        .padding(.vertical, 8)
                    }
                    .tint(Theme.connected)
                    .padding(.horizontal, Theme.gutter)
                    .frame(minHeight: 52)
                    .accessibilityIdentifier("skill.detail.enabled")
                }
                .card()

                if let error {
                    InlineError(text: error, identifier: "skill.detail.error")
                }

                Button {
                    error = model.runNow(skill)
                } label: {
                    Label {
                        Text("Run now")
                    } icon: {
                        Image.decorative(.play, size: Theme.iconStandard)
                    }
                }
                .buttonStyle(PrimaryButtonStyle())
                .disabled(!skill.enabled || model.isRunning)
                .accessibilityIdentifier("skill.detail.run")

                Button {
                    confirmingDelete = true
                } label: {
                    Label {
                        Text("Delete skill")
                    } icon: {
                        Image.decorative(.trash, size: Theme.iconStandard)
                    }
                }
                .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
                .accessibilityIdentifier("skill.detail.delete")
            }
            .padding(.horizontal, Theme.gutter)
            .padding(.top, 8)
            .padding(.bottom, 24)
        }
    }

    private func originLine(_ skill: Skill) -> String {
        skill.runs == 0 ? skill.kind.origin : "\(skill.kind.origin) · ran \(skill.runs) \(skill.runs == 1 ? "time" : "times")"
    }

    private func appsLine(_ skill: Skill) -> String {
        skill.apps.isEmpty ? "Any app your rules allow" : skill.apps.map(model.name(ofApp:)).joined(separator: ", ")
    }

    private func toolsLine(_ skill: Skill) -> String {
        if !skill.tools.isEmpty { return skill.tools.joined(separator: ", ") }
        return skill.confineToApps ? "Only those of these apps" : "All that your rules allow"
    }
}

private struct GuardrailRow: View {
    var title: String
    var value: String
    var identifier: String
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Theme.gap) {
            Image.decorative(.guardrail, size: Theme.iconStandard).foregroundStyle(Theme.textSecondary)
            AdaptiveStack(alignment: .firstTextBaseline) {
                Text(title).font(Theme.body).foregroundStyle(Theme.textPrimary).fixedSize(horizontal: false, vertical: true)
                Text(value)
                    .font(Theme.meta)
                    .foregroundStyle(Theme.textSoft)
                    .multilineTextAlignment(textSize.isAccessibilitySize ? .leading : .trailing)
                    .frame(maxWidth: .infinity, alignment: textSize.isAccessibilitySize ? .leading : .trailing)
            }
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.vertical, 14)
        .frame(minHeight: 52)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier(identifier)
    }
}

/// Wraps chips onto lines (phrases, filters, choices).
struct FlowLayout: Layout {
    var spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0, widest: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(ProposedViewSize(width: width, height: nil))
            if x > 0 && x + size.width > width {
                y += line + spacing
                x = 0
                line = 0
            }
            x += size.width + spacing
            line = max(line, size.height)
            widest = max(widest, x - spacing)
        }
        return CGSize(width: proposal.width ?? widest, height: y + line)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX, y = bounds.minY, line: CGFloat = 0
        for view in subviews {
            let size = view.sizeThatFits(ProposedViewSize(width: bounds.width, height: nil))
            if x > bounds.minX && x + size.width > bounds.maxX {
                y += line + spacing
                x = bounds.minX
                line = 0
            }
            view.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + spacing
            line = max(line, size.height)
        }
    }
}

// MARK: - Editor

/// Create or edit a Written skill. Every rule is the core's: Save sends the draft, and what the
/// core refuses appears next to the field it is about.
struct SkillEditorView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @State private var draft: SkillDraft
    /// What the form opened with: as long as nothing was changed, a swipe closes it.
    @State private var initial: SkillDraft
    @State private var error: SkillLibraryError?
    /// What Save refused. The message goes with the first change: "The name is still empty" stood
    /// beside a name that had just been typed.
    @State private var refused: SkillDraft?
    /// How often Save was refused: each time the form shows where.
    @State private var refusals = 0
    /// Saved, and on its way out: a second tap on Save would make a second skill.
    @State private var isSaved = false

    init(initial: SkillDraft) {
        _draft = State(initialValue: initial)
        _initial = State(initialValue: initial)
    }

    private var problem: String? { draft == refused ? error?.ownerText : nil }

    private func message(for field: SkillField) -> String? { error?.field == field ? problem : nil }

    var body: some View {
        NavigationStack {
            EditorPage(refusals: refusals, problem: problem) {
                if let general = message(for: .general) {
                    InlineError(text: general, identifier: "skill.edit.error.general")
                }

                EditorSection(title: "Name") {
                    EditorField(label: "Name", placeholder: "Leaving work", text: $draft.name, identifier: "skill.edit.name")
                    if let m = message(for: .name) { InlineError(text: m, identifier: "skill.edit.error.name") }
                }

                EditorSection(title: "Say") {
                    ForEach(draft.triggers.indices, id: \.self) { index in
                        HStack(spacing: Theme.gapSmall) {
                            EditorField(label: "Phrase \(index + 1)", placeholder: index == 0 ? "I'm leaving work" : "Another phrase",
                                        text: Binding(
                                            // Guarded: a removed row can be read once more.
                                            get: { draft.triggers.indices.contains(index) ? draft.triggers[index] : "" },
                                            set: { if draft.triggers.indices.contains(index) { draft.triggers[index] = $0 } }
                                        ),
                                        identifier: "skill.edit.trigger.\(index)")
                            if draft.triggers.count > 1 {
                                Button {
                                    draft.triggers.remove(at: index)
                                } label: {
                                    Image.decorative(.close, size: Theme.iconCompact)
                                        .foregroundStyle(Theme.textTertiary)
                                        .frame(width: Theme.minTarget, height: Theme.minTarget)
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel("Remove phrase \(index + 1)")
                                .accessibilityIdentifier("skill.edit.removeTrigger.\(index)")
                            }
                        }
                    }
                    AddRowButton(title: "Add a phrase", identifier: "skill.edit.addTrigger") { draft.triggers.append("") }
                    Text("Put what changes in braces: “text {person} {message}”. Jarvis takes it from your words, or asks.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textTertiary)
                        .fixedSize(horizontal: false, vertical: true)
                    if let m = message(for: .triggers) { InlineError(text: m, identifier: "skill.edit.error.triggers") }
                }

                EditorSection(title: "What it is for") {
                    EditorField(label: "What it is for", placeholder: "One line, if you like", text: $draft.summary, identifier: "skill.edit.summary")
                    if let m = message(for: .summary) { InlineError(text: m, identifier: "skill.edit.error.summary") }
                }

                EditorSection(title: "How to do it") {
                    TextEditor(text: $draft.instructions)
                        .font(Theme.body)
                        .foregroundStyle(Theme.textPrimary)
                        .scrollContentBackground(.hidden)
                        .frame(minHeight: 110)
                        .padding(8)
                        .overlay(alignment: .topLeading) {
                            // `TextEditor` has no placeholder. 13 and 16 pt are where its own first
                            // word stands: this field's 8 pt, and what iOS adds around the text.
                            if draft.instructions.isEmpty {
                                Text("Open Messages. Write to Sam that I am on my way.")
                                    .font(Theme.body)
                                    .foregroundStyle(Theme.textTertiary)
                                    .padding(.horizontal, 13)
                                    .padding(.vertical, 16)
                                    .allowsHitTesting(false)
                                    .accessibilityHidden(true)
                            }
                        }
                        .modifier(Bezeled(fill: Theme.well, radius: Theme.radiusElement, stroke: Theme.fieldBezel))
                        .accessibilityLabel("How to do it")
                        .accessibilityIdentifier("skill.edit.instructions")
                    Text("In your own words, as you would tell a person. Your rules always come first.")
                        .font(Theme.meta)
                        .foregroundStyle(Theme.textTertiary)
                        .fixedSize(horizontal: false, vertical: true)
                    if let m = message(for: .instructions) { InlineError(text: m, identifier: "skill.edit.error.instructions") }
                }

                EditorSection(title: "Apps") {
                    VStack(spacing: 0) {
                        ForEach(Array(model.skillAppChoices(initial.apps + draft.apps).enumerated()), id: \.element.id) { index, app in
                            if index > 0 { Divider().overlay(Theme.bezel) }
                            Toggle(isOn: Binding(
                                get: { draft.apps.contains(app.bundleId) },
                                set: { on in
                                    draft.apps.removeAll { $0 == app.bundleId }
                                    if on { draft.apps.append(app.bundleId) }
                                }
                            )) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(app.name).font(Theme.body).foregroundStyle(Theme.textPrimary)
                                    if !app.screen {
                                        Text("Denied in Apps. The skill does nothing there.")
                                            .font(Theme.meta)
                                            .foregroundStyle(Theme.warning)
                                    }
                                }
                            }
                            .tint(Theme.connected)
                            .padding(.horizontal, Theme.gutter)
                            .padding(.vertical, app.screen ? 0 : 6)
                            .frame(minHeight: 48)
                            .accessibilityIdentifier("skill.edit.app.\(app.bundleId)")
                        }
                    }
                    .card()
                    Toggle(isOn: $draft.confineToApps) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Stay inside these apps").font(Theme.body).foregroundStyle(Theme.textPrimary)
                            Text("While this skill runs, Jarvis does nothing in any other app.")
                                .font(Theme.meta)
                                .foregroundStyle(Theme.textSecondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    .tint(Theme.connected)
                    .padding(.horizontal, Theme.gutter)
                    .padding(.vertical, 10)
                    .card()
                    .accessibilityIdentifier("skill.edit.confine")
                    if let m = message(for: .apps) { InlineError(text: m, identifier: "skill.edit.error.apps") }
                    if let m = message(for: .tools) { InlineError(text: m, identifier: "skill.edit.error.tools") }
                }
            }
            .screenBackground()
            .navigationTitle(draft.id == nil ? "New skill" : "Edit skill")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .accessibilityIdentifier("skill.edit.cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") { save() }
                        .accessibilityIdentifier("skill.edit.save")
                }
            }
        }
        .presentationBackground(Theme.ground)
        .interactiveDismissDisabled(draft != initial)
    }

    private func save() {
        guard !isSaved else { return }
        // Empty rows are not saved. Without them a message's "Phrase 2" is the second row here too.
        let filled = draft.triggers.filter { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
        draft.triggers = filled.isEmpty ? [""] : filled
        switch model.saveSkill(draft) {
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

/// The page of a form. When Save is refused it scrolls to the message, which can be far from
/// where the owner is, and VoiceOver reads it.
struct EditorPage<Content: View>: View {
    /// Goes up by one each time Save is refused.
    var refusals: Int
    var problem: String?
    @ViewBuilder var content: Content

    var body: some View {
        ScrollViewReader { page in
            ScrollView {
                VStack(alignment: .leading, spacing: 20) { content }
                    .padding(.horizontal, Theme.gutter)
                    .padding(.vertical, 20)
            }
            // What was just added can be under the keyboard: dragging the form down puts it away,
            // while scrolling to another field keeps it.
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: refusals) { _, _ in
                withMotion(Theme.fast) { page.scrollTo(InlineError.scrollID, anchor: .center) }
                if let problem { announce(problem) }
            }
        }
    }
}

struct EditorSection<Content: View>: View {
    var title: String
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: Theme.gapSmall) {
            SectionLabel(text: title)
            content
        }
    }
}

/// A text field of a form: an example as its placeholder, and a name of its own for VoiceOver
/// (an example is no name).
struct EditorField: View {
    var label: String?
    var placeholder: String
    @Binding var text: String
    var identifier: String
    var mono = false

    var body: some View {
        TextField("", text: $text, prompt: Text(placeholder).foregroundColor(Theme.textTertiary))
            .font(mono ? Theme.mono : Theme.body)
            .autocorrectionDisabled(true)
            .fieldBox()
            .accessibilityLabel(label ?? placeholder)
            .accessibilityIdentifier(identifier)
    }
}
