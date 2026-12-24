import SwiftUI
import JarvisKit

/// The first run: four pages, from "just installed" to a first task that worked. It can be left
/// on every page and goes on there later. The runner's first start starts Jarvis anew, and then
/// it is on the same page again (`SetupProgress`).
struct FirstRunView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dynamicTypeSize) private var textSize

    private var step: SetupProgress.Step { model.setup.progress.step }
    private var page: FirstRunCopy.Page { FirstRunCopy.page(step) }

    var body: some View {
        VStack(spacing: 0) {
            header
            // A new page starts at its top, and so does the one with the first task's result.
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    ScreenTitle(title: page.title.text, subtitle: page.intro.text, identifier: "firstRun.title")
                    switch step {
                    case .welcome: FirstRunWelcome()
                    case .runner: FirstRunRunner()
                    case .model: SetupModelState()
                    case .tryIt: FirstRunTryIt()
                    }
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 16)
            }
            .id("\(step) \(model.setup.tryIt != nil)")
            FirstRunButtons()
        }
        .screenBackground()
        .task { await model.setup.watch() }
        .setupPages(active: !model.showingRun)
        .fullScreenCover(isPresented: $model.showingRun) {
            RunView()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
        .ownerPrompts(active: !model.showingRun)
        .modifier(OpenedBackupScene(active: !model.showingRun))
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: Theme.gap) {
                if step != .welcome {
                    HeaderButton(icon: .back, label: "Back", identifier: "firstRun.back") { model.setup.back() }
                }
                if !textSize.isAccessibilitySize { stepNumber.padding(.leading, step == .welcome ? 12 : 0) }
                Spacer(minLength: 0)
                Button("Later") { model.setup.leave() }
                    .font(Theme.rowTitle)
                    .foregroundStyle(Theme.textSoft)
                    .frame(minWidth: Theme.minTarget, minHeight: Theme.minTarget)
                    .contentShape(Rectangle())
                    .accessibilityHint("Closes these pages. You can go on with them from Ask or from Setup.")
                    .accessibilityIdentifier("firstRun.later")
            }
            // Large text: the step needs the whole width.
            if textSize.isAccessibilitySize { stepNumber.padding(.leading, 12) }
        }
        .padding(.leading, 8)
        .padding(.trailing, 16)
        .padding(.top, 8)
    }

    private var stepNumber: some View {
        Text("Step \(step.number) of \(SetupProgress.Step.allCases.count)")
            .font(Theme.meta.weight(.semibold))
            .foregroundStyle(Theme.textSecondary)
            .accessibilityIdentifier("firstRun.step")
    }
}

/// What it never does, and what it asks first.
private struct FirstRunWelcome: View {
    var body: some View {
        FirstRunList(title: FirstRunCopy.neverTitle, icon: .denied, lines: FirstRunCopy.never, identifier: "firstRun.never")
        FirstRunList(title: FirstRunCopy.asksTitle, icon: .guardrail, lines: FirstRunCopy.asks, identifier: "firstRun.asks")
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: BackupText.usedBefore.text)
            RestoreBackupRow().card()
        }
    }
}

/// A titled card of short lines.
private struct FirstRunList: View {
    var title: SetupText
    var icon: JarvisIcon
    var lines: [SetupText]
    var identifier: String

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(text: title.text)
            VStack(alignment: .leading, spacing: Theme.gap) {
                ForEach(Array(lines.enumerated()), id: \.offset) { index, line in
                    AdaptiveStack(alignment: .firstTextBaseline) {
                        Image.decorative(icon, size: Theme.iconStandard).foregroundStyle(Theme.textSecondary)
                        Text(line.text)
                            .font(Theme.body)
                            .foregroundStyle(Theme.textPrimary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("\(identifier).\(index)")
                }
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
        }
    }
}

/// The runner's state, and the steps to start it for as long as it is missing.
private struct FirstRunRunner: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        if let row = model.setup.report[.runner] {
            SetupStateLine(row: row)
            if !row.state.isReady {
                if let guide = guide(for: row.state.action) {
                    SetupGuideParts(parts: guide.parts)
                } else if let action = row.state.action {
                    SetupActionButton(action: action, check: .runner, identifier: "setup.fix.runner")
                }
            }
        }
    }

    /// The steps the runner's button would open, or how to start it while nothing is known yet;
    /// `nil` where the button leads elsewhere.
    private func guide(for action: SetupAction?) -> SetupGuide? {
        guard let action else { return .runner }
        guard case .page(let page) = action.kind, page.check == .runner else { return nil }
        return SetupGuide.on(page)
    }
}

/// The first task: what will happen, what is still missing for it, and how it went.
private struct FirstRunTryIt: View {
    @EnvironmentObject private var model: AppModel

    var body: some View {
        if let result = model.setup.tryIt {
            VStack(alignment: .leading, spacing: Theme.gapSmall) {
                Label {
                    Text(result.title.text).font(Theme.rowTitle).foregroundStyle(Theme.textPrimary)
                } icon: {
                    Image.decorative(result.isGood ? .success : .warning, size: Theme.iconProminent)
                        .foregroundStyle(result.isGood ? Theme.connected : Theme.warning)
                }
                Text(result.sentence.text).font(Theme.body).foregroundStyle(Theme.textSoft)
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card()
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(result.title.text). \(result.sentence.text)")
            .accessibilityIdentifier("firstRun.result")
        }
        if let block = model.setup.report.knownBlock(for: .task) {
            VStack(alignment: .leading, spacing: Theme.gap) {
                Text(block.sentence.text)
                    .font(Theme.body)
                    .foregroundStyle(Theme.textPrimary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("firstRun.missing")
                SetupActionButton(action: block.action, check: block.actionOwner, identifier: "firstRun.fix")
            }
            .padding(Theme.gutter)
            .frame(maxWidth: .infinity, alignment: .leading)
            .card(fill: Theme.warningFill)
        }
        FirstRunList(title: FirstRunCopy.tryItTitle, icon: .wayScreen, lines: FirstRunCopy.tryIt, identifier: "firstRun.see")
    }
}

/// The buttons under every page: on with it, or on without it.
private struct FirstRunButtons: View {
    @EnvironmentObject private var model: AppModel

    private var step: SetupProgress.Step { model.setup.progress.step }

    var body: some View {
        VStack(spacing: Theme.gapSmall) {
            switch step {
            case .welcome:
                Button("Set it up") { model.setup.next() }
                    .buttonStyle(PrimaryButtonStyle())
                    .accessibilityIdentifier("firstRun.next")
            case .runner, .model:
                if model.setup.isDone(step) {
                    Button("Next") { model.setup.next() }
                        .buttonStyle(PrimaryButtonStyle())
                        .accessibilityIdentifier("firstRun.next")
                } else {
                    Button("Do this later") { model.setup.next() }
                        .buttonStyle(SecondaryButtonStyle())
                        .accessibilityHint("Goes on to the next step.")
                        .accessibilityIdentifier("firstRun.skip")
                }
            case .tryIt:
                tryIt
            }
        }
        .padding(.horizontal, Theme.gutter)
        .padding(.top, Theme.gapSmall)
        .padding(.bottom, 12)
    }

    @ViewBuilder private var tryIt: some View {
        let good = model.setup.tryIt?.isGood == true
        if !good {
            Button(model.setup.tryIt == nil ? "Start the task" : "Try again") { model.startTryIt() }
                .buttonStyle(PrimaryButtonStyle())
                .disabled(model.isRunning || model.setup.report.knownBlock(for: .task) != nil)
                .accessibilityIdentifier("firstRun.tryIt")
            Button("Finish without it") { model.setup.finish() }
                .buttonStyle(SecondaryButtonStyle())
                .accessibilityIdentifier("firstRun.finish")
        } else {
            Button("Start using Jarvis") { model.setup.finish() }
                .buttonStyle(PrimaryButtonStyle())
                .accessibilityIdentifier("firstRun.finish")
        }
    }
}

// MARK: - Over the tabs

/// The setup's pages as sheets. Applied to the tabs and to the first run; only one of them is
/// active at a time (nothing can be presented from under a full-screen cover). A page makes room
/// for a question of Jarvis's, which is a sheet as well, and comes back when it is answered.
private struct SetupPages: ViewModifier {
    @EnvironmentObject private var model: AppModel
    var active: Bool

    func body(content: Content) -> some View {
        content.sheet(item: Binding(
            get: { active && model.prompt == nil ? model.setupPage : nil },
            set: { page in if active, model.prompt == nil { model.setupPage = page } }
        )) { page in
            SetupPageSheet(page: page)
                .runBehindSheet()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
    }
}

extension View {
    func setupPages(active: Bool) -> some View {
        modifier(SetupPages(active: active))
    }

    /// Everything of the setup that lies over the tabs: the first run, the pages, and the way to
    /// Ask, where the notice says why a task did not start.
    func setupScreens(tab: Binding<AppTab>) -> some View {
        modifier(SetupScreens(tab: tab))
    }
}

private struct SetupScreens: ViewModifier {
    @EnvironmentObject private var model: AppModel
    @Binding var tab: AppTab

    func body(content: Content) -> some View {
        content
            .fullScreenCover(isPresented: Binding(
                get: { model.setup.isFirstRunOpen },
                set: { open in if !open { model.setup.leave() } }
            )) {
                FirstRunView()
                    .environmentObject(model)
                    .preferredColorScheme(.dark)
            }
            .setupPages(active: !model.setup.isFirstRunOpen && !model.showingRun && !model.showingWorkflowRun)
            // A control or the Lock Screen widget opened Ask: nothing of the setup stays over it.
            // `initial`: it may have started Jarvis, before this view was there.
            .onChange(of: model.askOpenings, initial: true) { _, count in
                guard count > 0 else { return }
                model.setupPage = nil
                if model.setup.isFirstRunOpen { model.setup.leave() }
            }
            .onChange(of: model.setup.refusedStarts) { _, _ in
                tab = .ask
                guard let notice = model.setup.notice else { return }
                announce("\(notice.title.text). \(notice.sentence.text)")
            }
    }
}
