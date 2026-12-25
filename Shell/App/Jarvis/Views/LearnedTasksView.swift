import SwiftUI
import JarvisCore
import JarvisKit

/// Learned tasks: the words each one starts at, the steps Jarvis then repeats, and "Forget" for
/// one or for all.
struct LearnedTasksView: View {
    /// What the question "Forget?" is about.
    private enum Forgetting {
        case one(RoutineInfo)
        case all(Int)

        var title: String {
            switch self {
            case .one(let routine): "Forget \u{201C}\(routine.words)\u{201D}?"
            case .all(let count): count == 1 ? "Forget the learned task?" : "Forget all \(count) learned tasks?"
            }
        }

        /// The one's; `nil` for all.
        var id: String? {
            switch self {
            case .one(let routine): routine.id
            case .all: nil
            }
        }
    }

    @EnvironmentObject private var model: AppModel
    /// `nil` until they are read.
    @State private var routines: [RoutineInfo]?
    /// Whose steps are shown.
    @State private var open: Set<String> = []
    @State private var forgetting: Forgetting?
    @State private var problem: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                ScreenTitle(title: "Learned tasks",
                            subtitle: "Ask in these words, and Jarvis repeats what it did before. It still asks you at the same points.",
                            identifier: "learned.title")
                if let problem { InlineError(text: problem, identifier: "learned.problem") }
                if let routines { list(routines) }
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 24)
        }
        .screenBackground()
        .navigationBarTitleDisplayMode(.inline)
        // An alert, as everywhere: iOS hangs a dialog beside its button, without Cancel.
        .alert(
            forgetting?.title ?? "Forget it?",
            isPresented: Binding(get: { forgetting != nil }, set: { if !$0 { forgetting = nil } }),
            presenting: forgetting
        ) { choice in
            Button("Forget", role: .destructive) {
                Task { problem = await model.forgetLearnedTask(choice.id) }
            }
            .accessibilityIdentifier("learned.confirmForget")
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("Jarvis can still do it: it finds its own way again, and learns it again when that works.")
        }
        // Again when a task has ended or something was forgotten.
        .task(id: model.memory.flows) { await read() }
    }

    private func read() async {
        do {
            let all = try await model.learnedTasks()
            guard !Task.isCancelled else { return }
            routines = all
        } catch {
            guard !Task.isCancelled else { return }
            routines = nil
            problem = "Jarvis cannot read what it has learned. Unlock the phone and open this page again."
        }
    }

    @ViewBuilder private func list(_ routines: [RoutineInfo]) -> some View {
        if routines.isEmpty {
            Text("Nothing learned yet. When a task has worked, Jarvis keeps its steps and does it faster the next time.")
                .font(Theme.body)
                .foregroundStyle(Theme.textSecondary)
                .accessibilityIdentifier("learned.empty")
        } else {
            LongList(count: routines.count, spacing: Theme.gap) {
                ForEach(Array(routines.enumerated()), id: \.element.id) { index, routine in
                    LearnedTaskCard(routine: routine, app: model.name(ofApp: routine.app), isOpen: open.contains(routine.id),
                                    identifier: "learned.task.\(index)") {
                        withMotion(Theme.medium) { open.formSymmetricDifference([routine.id]) }
                    } forget: {
                        forgetting = .one(routine)
                    }
                }
            }
            Button("Forget all") { forgetting = .all(routines.count) }
                .buttonStyle(SecondaryButtonStyle(foreground: Theme.errorText))
                .accessibilityIdentifier("learned.forgetAll")
        }
    }
}

/// One learned task: its words, the app and how often it was done; its steps on demand.
private struct LearnedTaskCard: View {
    var routine: RoutineInfo
    var app: String
    var isOpen: Bool
    var identifier: String
    var toggle: () -> Void
    var forget: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button(action: toggle) {
                HStack(spacing: Theme.gap) {
                    VStack(alignment: .leading, spacing: 3) {
                        Text("\u{201C}\(routine.words)\u{201D}").font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                        Text("\(app) · \(OwnerText.done(times: Int(routine.uses)))").font(Theme.meta).foregroundStyle(Theme.textSecondary)
                        if routine.retired {
                            Text("Not used now: it stopped fitting. Jarvis learns it again when the task works again.")
                                .font(Theme.meta)
                                .foregroundStyle(Theme.warning)
                        }
                    }
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 0)
                    Image.decorative(isOpen ? .chevronDown : .chevronRight, size: Theme.iconCompact)
                        .foregroundStyle(Theme.textTertiary)
                }
                .padding(Theme.gutter)
                .frame(minHeight: Theme.minTarget)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint(isOpen ? "Closes the steps" : "Shows what Jarvis does")
            .accessibilityValue(isOpen ? "open" : "closed")
            .accessibilityIdentifier(identifier)
            if isOpen {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(Array(routine.steps.enumerated()), id: \.offset) { index, step in
                        Text("\(index + 1). \(step)").font(Theme.meta).foregroundStyle(Theme.textSoft)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, Theme.gutter)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("\(identifier).steps")
                Button(action: forget) {
                    Label {
                        Text("Forget")
                    } icon: {
                        Image.decorative(.trash, size: Theme.iconCompact)
                    }
                    .font(Theme.meta.weight(.semibold))
                    .foregroundStyle(Theme.errorText)
                    .padding(.horizontal, Theme.gutter)
                    .frame(minHeight: Theme.minTarget)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Forget \(routine.words)")
                .accessibilityIdentifier("\(identifier).forget")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .card()
    }
}
