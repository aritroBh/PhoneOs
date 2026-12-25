import Foundation
import UIKit
import JarvisCore
import JarvisKit

/// What the model screen shows: a copy of what `PhoneModels` says, taken after every change,
/// and what belongs to the screen alone.
struct ModelScreenState: Equatable {
    var items: [ModelItem] = []
    /// The one to get when there is none (`ModelLibrary.recommended`).
    var recommended: String?
    /// Why no model file can be used or fetched now, in the owner's words.
    var problem: String?
    /// Something about a model that has no row any more.
    var notice: String?
    /// This installation's memory, when it is too little for one of the models.
    var memoryNote: String?
    var isImporting = false
    var apple = AppleModelAvailability.notSupported
    /// The model tasks run on, as the owner chose it.
    var chosenName = ""
    /// Why it cannot run a task now.
    var refusal: String?
    /// iOS calls the phone's heat critical: nothing is wrong with the model.
    var isTooHot = false

    /// Why the last touch on a model's row (by its id), or on Import (`importKey`), did not do
    /// what it says.
    var messages: [String: String] = [:]
    static let importKey = "import"
    /// The question whether a download may use mobile data.
    var mobileData: MobileDataQuestion?
    var isTrying = false
    var trial: ModelTrial?
    var trialProblem: String?

    struct MobileDataQuestion: Equatable {
        var id: String
        var name: String
        var data: ModelDataQuestion
    }
}

/// The models on this phone: which way runs the tasks, and the touches of the model screen.
/// The rules are in JarvisKit (`PhoneModels`, `ModelLibrary`, `LocalModelRuntime`).
extension AppModel {
    static func makePhoneModels(_ launch: LaunchOptions, _ paths: JarvisPaths) -> PhoneModels {
        if launch.playground {
            // No network and no model: two small files, made in this process. A download takes
            // about 2 s, with the slow demo phone about 30 s (to look at it, and to stop it).
            return ScriptedModels.phoneModels(directory: paths.models, network: launch.modelOnMobileData ? .limited(.mobileData) : .open,
                                              littleMemory: launch.modelLittleMemory,
                                              step: launch.gallery.demoSlow ? .seconds(3) : .milliseconds(250))
        }
        let files = ModelFiles(directory: paths.models)
        let memory = ProcessMemory()
        return PhoneModels(
            library: ModelLibrary(files: files, transfer: ModelDownloader.session(files: files), network: PhoneNetwork(), memory: memory),
            runtime: LocalModelRuntime(engine: CoreLocalEngine(), memory: memory),
            apple: AppleModel()
        )
    }

    /// At the end of `init`.
    func startPhoneModels() {
        let library = phoneModels.library
        library.onChange = { [weak self] in self?.mirrorModels() }
        library.onInstalled = { [weak self] in self?.modelInstalled($0) }
        let runtime = phoneModels.runtime
        // Behind another app the engine rests in between, or iOS would end Jarvis. It can be
        // started there too, by a Shortcut or by the end of a download.
        runtime.setInFront(UIApplication.shared.applicationState != .background)
        let words: [(Notification.Name, @Sendable (LocalModelRuntime) -> Void)] = [
            (UIApplication.didReceiveMemoryWarningNotification, { $0.memoryWarning() }),
            (UIApplication.didEnterBackgroundNotification, { $0.setInFront(false) }),
            (UIApplication.willEnterForegroundNotification, { $0.setInFront(true) }),
            // Whatever iOS said, or did not say, while Jarvis was starting: now it is in front.
            (UIApplication.didBecomeActiveNotification, { $0.setInFront(true) }),
        ]
        modelObservers = words.map { name, tell in
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in tell(runtime) }
        }
        // A download is handed to iOS a few pieces at a time while Jarvis is in front, and all of
        // it when Jarvis leaves. That is before the background: what is asked for from there iOS
        // puts off.
        if UIApplication.shared.applicationState != .background { library.cameToFront() }
        let changes: [(Notification.Name, @MainActor @Sendable () -> Void)] = [
            (UIApplication.didBecomeActiveNotification, { library.cameToFront() }),
            (UIApplication.willResignActiveNotification, { Self.handDownloadsOver(library) }),
            (PhoneHeat.changed, { [weak self] in self?.phoneHeatChanged() }),
        ]
        runtime.setHeat(.now)
        modelObservers += changes.map { name, tell in
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in MainActor.assumeIsolated { tell() } }
        }
        // What the screens show of the models comes with the library's first report and, for
        // Apple's model, when Jarvis is in front: Ask is drawn without either. The list itself is
        // read here: a shortcut that has started Jarvis asks for a model right after this.
        library.readList()
        Task { await library.start() }
    }

    /// The model works less, or not at all: the model screen says so.
    private func phoneHeatChanged() {
        phoneModels.runtime.setHeat(.now)
        mirrorModels()
    }

    /// Jarvis must not be suspended before iOS has what is still to be fetched.
    private static func handDownloadsOver(_ library: ModelLibrary) {
        let time = UIApplication.shared.beginBackgroundTask(withName: "Model download")
        Task { @MainActor in
            // It takes a moment. The limit is well below the 30 s or so that iOS gives an app that
            // asks for time, after which it would close Jarvis.
            await library.leaveFront(within: .seconds(5))
            UIApplication.shared.endBackgroundTask(time)
        }
    }

    /// The list of models could not be read, and perhaps can be now (the phone was unlocked, or a
    /// shortcut asks): at once, what belongs to it afterwards.
    func readModelsIfBlocked() {
        let library = phoneModels.library
        guard library.problem != nil, library.readList() else { return }
        Task { await library.reloadIfBlocked() }
    }

    /// Jarvis is in front again: the owner may have unlocked the phone, or switched Apple
    /// Intelligence on.
    func phoneModelsBecameActive() {
        phoneModels.cameToFront()
        refreshAppleModel()
        mirrorModels()
        Task { [phoneModels] in await phoneModels.library.reloadIfBlocked() }
    }

    /// iOS woke Jarvis because its downloads have ended (`JarvisAppDelegate`): the file is
    /// checked, or iOS gets what is still missing, before Jarvis is suspended again. 20 s: Apple
    /// names no limit for this wake-up, and 30 s for others; what is not done by then goes on the
    /// next time Jarvis runs.
    func modelDownloadsEnded() async {
        await phoneModels.library.settle(within: .seconds(20))
    }

    private func refreshAppleModel() {
        Task {
            let apple = await phoneModels.appleAvailabilityForScreen()
            if apple != modelScreen.apple { modelScreen.apple = apple }
        }
    }

    /// Not while Jarvis is in the background (a download goes on there and reports every
    /// megabyte): `sceneIsVisible` calls it when Jarvis can be seen again.
    func mirrorModels() {
        guard isVisible else { return }
        let library = phoneModels.library
        var screen = modelScreen
        screen.items = library.items
        screen.recommended = library.recommended
        screen.problem = library.problem ?? phoneModels.engineProblem
        screen.notice = library.notice
        screen.memoryNote = library.memoryNote
        screen.isImporting = library.isImporting
        screen.chosenName = phoneModels.name(for: settings)
        screen.refusal = phoneModels.refusal(for: settings)
        screen.isTooHot = phoneModels.runtime.isTooHot
        // Only a change redraws the screens (a download reports many times a second), and the
        // name of the model only those that show no more than that.
        if screen != modelScreen { modelScreen = screen }
        if screen.chosenName != chosenModelName { chosenModelName = screen.chosenName }
        setupModelsChanged()
        followProblem()
        if !launch.playground, let status = phoneModels.status(for: settings), status != modelStatus { modelStatus = status }
    }

    // MARK: - What the rest of the app asks

    /// Why no task can start for want of a model; nil when one can. The playground's tasks run
    /// on the scripted demo model and need none, unless a test asks for the rule.
    var modelProblem: String? {
        if launch.playground, !launch.modelNeeded { return nil }
        return phoneModels.refusal(for: settings)
    }

    /// What the result of a run offers when its model was the trouble.
    func modelOffer(after run: LiveRun) -> ModelOffer? { phoneModels.offer(after: run, with: settings) }

    var modelIsOnThisPhone: Bool { !launch.playground && settings.modelBackend != .openAICompatible }

    /// The state of the chosen model for the Model tile; a server is asked over the network.
    func modelConnection(_ probe: ConnectionProbe) async -> ConnectionStatus {
        if let status = phoneModels.status(for: settings) { return status }
        return await probe.model(settings.modelBaseURL)
    }

    /// Any change of the settings.
    func modelSettingsChanged(from old: JarvisSettings) {
        if settings.modelBackend != old.modelBackend || settings.onDeviceModel != old.onDeviceModel {
            phoneModels.settingsChanged(settings)
            modelScreen.trial = nil
            modelScreen.trialProblem = nil
            // A server has to be asked again.
            if !launch.playground { modelStatus = .unknown }
        } else if settings.modelName == old.modelName {
            return
        }
        mirrorModels()
    }

    // MARK: - Choosing

    /// The first model is also the chosen one: there is nothing to choose between. A choice
    /// the owner made is never changed.
    private func modelInstalled(_ id: String) {
        if settings.onDeviceModel == nil { settings.onDeviceModel = id }
        mirrorModels()
    }

    func chooseModel(_ id: String) {
        settings.onDeviceModel = id
        settings.modelBackend = .onDevice
    }

    func chooseAppleModel() { settings.modelBackend = .apple }

    func chooseModelServer() { settings.modelBackend = .openAICompatible }

    /// Whether tasks run on the installed model `id`.
    func isChosenModel(_ id: String) -> Bool { settings.modelFile == id }

    // MARK: - Getting and deleting

    /// Download, Continue and Try again. `useMobileData`: the owner was told the size and said
    /// yes.
    func downloadModel(_ id: String, useMobileData: Bool = false) {
        Task { await getModel(id, useMobileData: useMobileData) }
    }

    /// The same; false when the model screen has something to ask or to say first.
    @discardableResult
    func getModel(_ id: String, useMobileData: Bool = false) async -> Bool {
        modelScreen.messages[id] = nil
        switch await phoneModels.library.download(id, useMobileData: useMobileData) {
        case .started:
            return true
        case .asksForMobileData(let question):
            let name = modelScreen.items.first { $0.id == id }?.entry.name ?? id
            modelScreen.mobileData = .init(id: id, name: name, data: question)
        case .refused(let why):
            modelScreen.messages[id] = why
        }
        return false
    }

    /// "Wait for Wi-Fi" in that question: the download begins by itself once there is some.
    func downloadModelOnWiFi(_ id: String) {
        modelScreen.messages[id] = nil
        Task {
            if case .refused(let why) = await phoneModels.library.downloadOnWiFi(id) { modelScreen.messages[id] = why }
        }
    }

    func pauseModel(_ id: String) { phoneModels.library.pause(id) }

    func cancelModel(_ id: String) {
        modelScreen.messages[id] = nil
        phoneModels.library.cancel(id)
    }

    func deleteModel(_ id: String) {
        Task {
            let refusal = await phoneModels.library.delete(id)
            modelScreen.messages[id] = refusal
            if refusal == nil, settings.onDeviceModel == id { settings.onDeviceModel = nil }
        }
    }

    /// A model file the owner picked in Files.
    func importModel(_ picked: Result<URL, any Error>) {
        modelScreen.messages[ModelScreenState.importKey] = nil
        Task {
            do {
                let file = try picked.get()
                // Outside Jarvis's own folder a file may be read between these two calls only.
                let opened = file.startAccessingSecurityScopedResource()
                defer { if opened { file.stopAccessingSecurityScopedResource() } }
                try await Self.bringOntoPhone(file)
                _ = try await phoneModels.library.importFile(file, name: file.lastPathComponent).get()
            } catch let refusal as ModelUnavailable {
                modelScreen.messages[ModelScreenState.importKey] = refusal.description
            } catch {
                modelScreen.messages[ModelScreenState.importKey] = "The file could not be opened (\(error.localizedDescription))."
            }
        }
    }

    /// A file in iCloud Drive or another app's storage may have to be fetched first: iOS does
    /// that before it lets a coordinated reader in.
    nonisolated static func bringOntoPhone(_ file: URL) async throws {
        let coordinator = NSFileCoordinator()
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, any Error>) in
            coordinator.coordinate(with: [NSFileAccessIntent.readingIntent(with: file)], queue: OperationQueue()) { error in
                if let error {
                    continuation.resume(throwing: error)
                } else {
                    continuation.resume()
                }
            }
        }
    }

    func dismissModelNotice() { phoneModels.library.dismissNotice() }

    // MARK: - Trying

    /// "Try it": one fixed prompt to the chosen model, with the time it took. Nothing on the
    /// phone is read or touched.
    func tryModel() {
        guard modelTrial == nil else { return }
        modelScreen.isTrying = true
        modelScreen.trial = nil
        modelScreen.trialProblem = nil
        let settings = settings
        modelTrial = Task {
            let result = await phoneModels.tryIt(settings, isBusy: center.isBusy || phoneTestState.isRunning) {
                try ModelBackendFactory.make(settings: settings, screenshots: ScreenshotStore())
            }
            modelTrial = nil
            modelScreen.isTrying = false
            switch result {
            case .success(let trial): modelScreen.trial = trial
            case .failure(let why): modelScreen.trialProblem = why.description
            }
        }
    }

    func stopTryingModel() { modelTrial?.cancel() }
}
