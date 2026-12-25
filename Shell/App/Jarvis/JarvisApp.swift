import SwiftUI
import JarvisKit

@main
struct JarvisApp: App {
    @UIApplicationDelegateAdaptor(JarvisAppDelegate.self) private var delegate
    @StateObject private var model = AppModel.shared

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(model)
                .preferredColorScheme(.dark)
                .tint(Theme.textPrimary)
        }
    }
}

/// The tabs: Ask · Skills · Workflows · Apps · Control (PLAN §2.7). In playground mode the
/// Playground tab (the QA fixture screens) comes first and Workflows moves to a row in
/// Control, so the bar keeps five tabs (a sixth would hide tabs behind "More").
enum AppTab: Hashable {
    case playground, ask, skills, workflows, apps, control
}

struct RootView: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.scenePhase) private var scenePhase
    @State private var tab: AppTab = LaunchOptions.current.showsPlayground ? .playground : .ask

    var body: some View {
        // `tabItem` + `tag` (stable since iOS 13) rather than the iOS 18 `Tab` builder, so
        // the optional tabs are plain `if`s.
        TabView(selection: $tab) {
            if model.launch.showsPlayground {
                PlaygroundView()
                    .tabItem { Label("Playground", systemImage: JarvisIcon.playground.rawValue) }
                    .tag(AppTab.playground)
            }
            AskView()
                .tabItem { Label("Ask", systemImage: JarvisIcon.ask.rawValue) }
                .tag(AppTab.ask)
            SkillsView()
                .tabItem { Label("Skills", systemImage: JarvisIcon.skills.rawValue) }
                .tag(AppTab.skills)
            if !model.launch.showsPlayground {
                NavigationStack { WorkflowsView() }
                    .tabItem { Label("Workflows", systemImage: JarvisIcon.workflows.rawValue) }
                    .tag(AppTab.workflows)
            }
            // The Model tile opens the model screen.
            NavigationStack { AppsView().toolbar(.hidden, for: .navigationBar) }
                .tabItem { Label("Apps", systemImage: JarvisIcon.apps.rawValue) }
                .tag(AppTab.apps)
            ControlView()
                .tabItem { Label("Control", systemImage: JarvisIcon.rules.rawValue) }
                .tag(AppTab.control)
        }
        // On every page: the keyboard covers the tab bar, and a drag on the page puts it away.
        .scrollDismissesKeyboard(.immediately)
        .questionWaits()
        .overlay(alignment: .bottom) { RefusedChange() }
        // Which skill, or the values a skill needs (from Ask or a skill's Run now). The run
        // starts once the sheet is gone: a full-screen cover cannot start while a sheet is
        // still being dismissed.
        .sheet(item: $model.skillChoice, onDismiss: { model.skillSheetDismissed() }) { choice in
            SkillChoiceSheet(choice: choice)
                .runBehindSheet()
                .environmentObject(model)
                .preferredColorScheme(.dark)
        }
        // The run view covers the tabs (the tab bar is hidden while Jarvis acts), and so does the
        // Away screen. The first run has its own: nothing can come up here under it.
        .runCover(active: !model.setup.isFirstRunOpen)
        .ownerPrompts(active: model.covers.shown == nil && !model.setup.isFirstRunOpen)
        .onChange(of: scenePhase) { _, phase in
            model.sceneBecameActive(phase == .active)
        }
        .onAppear {
            if model.launch.gallery.isPictured { GalleryRemote.listen() }
            if model.launch.gallery.asksLongQuestion { model.askLongQuestion() }
        }
        // Voice's scene, from the first phase on: active, covered (inactive) or background.
        .onChange(of: scenePhase, initial: true) { _, phase in
            model.voiceSceneChanged(phase)
            model.sceneIsVisible(phase != .background)
        }
        .modifier(BackgroundScene(tab: $tab))
        .modifier(PhoneTestScene())
        .setupScreens(tab: $tab)
        .modifier(OpenedBackupScene(above: 0, active: !model.showingRun && !model.showingWorkflowRun && model.awayPhase == .off
            && !model.setup.isFirstRunOpen))
        .task {
            await model.refresh()
            model.startSchedulerLoop()
            await model.checkConnections()
        }
    }
}

/// What lies over everything else: the run view of a task, or of a workflow (the step chain, with
/// the session inside), or the Away screen (the explanation the first time, then the black
/// screen). One cover for all of them: where a workflow starts over a task's open result, or in
/// Away mode, only its content changes, while a second cover could not come up as long as the
/// first is being dismissed.
struct RunCover: ViewModifier {
    @EnvironmentObject private var model: AppModel
    var active: Bool
    /// How many covers there are below it.
    var above = 0

    func body(content: Content) -> some View {
        content.modifier(LastingCover(isWanted: { active && model.covers.shown != nil }, above: above,
                                      wentAway: { model.dismissCover() }) {
            switch model.covers.last {
            case .task: RunView()
            case .workflow: WorkflowRunView()
            case .away: AwayModeView()
            }
        })
    }
}

/// A full-screen cover that comes up whatever is on the screen when it is wanted: the run view, the
/// first run. It is asked for only while nothing else is up: for the cover of an outer view iOS
/// takes an open sheet away, with everything that was typed into it, and its own questions
/// ("Delete?") as well (iOS 26.5, run 51686808243).
struct LastingCover<Cover: View>: ViewModifier {
    @EnvironmentObject private var model: AppModel
    /// Asked each time and not kept: that a cover is gone iOS also reports after it was taken away.
    var isWanted: @MainActor () -> Bool
    /// How many covers there are below it.
    var above = 0
    /// It is gone although it is wanted.
    var wentAway: @MainActor () -> Void
    @ViewBuilder var cover: @MainActor () -> Cover
    /// iOS is asked for it.
    @State private var asked = false

    func body(content: Content) -> some View {
        content
            .fullScreenCover(isPresented: Binding(
                get: { isWanted() && asked },
                set: { presented in if !presented, isWanted(), asked { wentAway() } }
            )) {
                Group { cover() }
                    .environmentObject(model)
                    .preferredColorScheme(.dark)
            }
            .onChange(of: isWanted(), initial: true) { _, wanted in asked = wanted && Presented.count == above }
            // What was up goes, or iOS dropped the cover (it does when it is asked for while
            // something is on its way out, and does not come back to it: a run would go on with
            // no view, no question and no Stop). Then it is asked for, or asked for anew.
            .task(id: isWanted() && model.appIsActive) {
                while isWanted(), model.appIsActive, !Task.isCancelled {
                    try? await Task.sleep(for: .milliseconds(asked ? 1000 : 250))
                    guard !Task.isCancelled, isWanted(), Presented.count == above else { continue }
                    asked = false
                    try? await Task.sleep(for: .milliseconds(50))
                    asked = isWanted()
                }
            }
    }
}

/// What lies over the window's own screen now, whoever put it there: sheets and covers of
/// SwiftUI, questions and pickers of iOS.
@MainActor
enum Presented {
    private static var stack: [UIViewController] {
        let roots = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows).compactMap(\.rootViewController)
        return roots.map { root in Array(sequence(first: root, next: \.presentedViewController).dropFirst()) }
            .max { $0.count < $1.count } ?? []
    }

    static var count: Int { stack.count }

    /// A question like "Delete this workflow?" is in front.
    static var isQuestion: Bool { stack.last is UIAlertController }
}

/// Presents the pending confirmation or question as a bottom sheet. Applied to the root
/// and to the run view; only one of them is active at a time (a presentation cannot start
/// from under a full-screen cover).
struct OwnerPrompts: ViewModifier {
    @EnvironmentObject private var model: AppModel
    var active: Bool
    /// The question whose sheet is up. A sheet on its way out must not put the next one aside.
    @State private var shown: HumanPrompt.ID?

    func body(content: Content) -> some View {
        content.sheet(item: Binding(
            get: { active ? model.question.onSheet : nil },
            set: { newValue in
                // Swiped down: no answer. Only the buttons of the sheet give one.
                if newValue == nil, active, let shown { model.putAside(shown) }
            }
        )) { prompt in
            Group {
                switch prompt {
                case .confirm(_, let request):
                    ConfirmationSheet(prompt: prompt, request: request)
                case .question(_, let text):
                    QuestionSheet(prompt: prompt, question: text)
                case .yesNo(_, let text):
                    YesNoSheet(prompt: prompt, question: text)
                }
            }
            .environmentObject(model)
            .preferredColorScheme(.dark)
            .onChange(of: prompt.id, initial: true) { _, id in shown = id }
        }
    }
}

extension View {
    func runCover(active: Bool, above: Int = 0) -> some View {
        modifier(RunCover(active: active, above: above))
    }

    func ownerPrompts(active: Bool) -> some View {
        modifier(OwnerPrompts(active: active))
    }
}
