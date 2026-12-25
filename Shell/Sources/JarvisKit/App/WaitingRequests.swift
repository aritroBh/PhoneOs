import Foundation
import JarvisCore

/// Something the owner typed while a task ran, to be done next.
public struct WaitingRequest: Codable, Sendable, Equatable, Identifiable {
    public let id: String
    public let text: String
    /// There is a password, a code or a number like that in the words (`keptTask`, the rule of the
    /// past tasks): they are never written to the disk, so a restart loses this request.
    public private(set) var isPrivate = false

    private enum CodingKeys: CodingKey { case id, text }

    public init(id: String = UUID().uuidString, text: String) {
        self.id = id
        self.text = text
        // Refused by the core: then nothing of it is kept.
        isPrivate = (try? keptTask(words: text, answers: []).hides) ?? true
    }
}

/// "Do this next": what the owner typed on Ask while a task ran, in that order, at most three.
///
/// The next one starts by itself only when the run before it ended as done and the owner said No to
/// nothing in it. After anything else (a failure, a No, Stop, a start that came to nothing, a restart
/// of Jarvis) the list stays and waits for a touch on "Go on with the next one" (`takeByTouch`);
/// after that touch the others follow by themselves again.
///
/// A request starts like any task the owner typed (`AskDesk.ask`), with the same questions. When
/// Jarvis is behind another app by then, nobody has just touched the phone for it
/// (`UnaskedRun.next`): the owner is told first, and it begins on Jarvis's own page.
///
/// Only `add` puts something in, and only the field for it on Ask calls that. What the microphone
/// hears, what a paired device sends and what a workflow runs never gets here: while something runs
/// they are refused as busy.
@MainActor
public final class WaitingRequests {
    /// Enough for what somebody thinks of while a task runs. A longer plan is a workflow.
    public nonisolated static let most = 3

    /// What the screens show.
    public struct State: Sendable, Equatable {
        /// In the order in which they are done.
        public fileprivate(set) var requests: [WaitingRequest] = []
        /// The first one starts only with the owner's touch.
        public fileprivate(set) var needsTouch = false

        public init() {}
        public var isFull: Bool { requests.count >= WaitingRequests.most }
    }

    /// Why a request is not in the list, or still is.
    public enum Problem: Error, Sendable, Equatable, CustomStringConvertible {
        case full
        /// Nothing to do, or more than a task may have.
        case words(TaskCenter.Refusal)
        case unsaved(String)

        public var description: String {
            switch self {
            case .full: "Three requests are waiting. Remove one first."
            case .words(let refusal): refusal.description
            case .unsaved(let why): "The list could not be saved (\(why)), so nothing was changed."
            }
        }
    }

    private struct Entry: Equatable {
        var request: WaitingRequest
        /// Waits for the owner's touch, whatever ends well before it.
        var isHeld: Bool
    }

    private enum Run: Equatable {
        case task(UUID)
        case workflow(String)
    }

    /// A request is being started because the one before it ended as done.
    public var startsByItself: Bool { starting?.byItself ?? false }
    public private(set) var state = State()
    /// Called after every change of `state`.
    public var onChange: (@MainActor () -> Void)?

    private let center: TaskCenter
    private let store: WaitingRequestStore
    private let isInFront: @MainActor () -> Bool
    private let ask: @MainActor (String, UnaskedRun?) -> Bool

    private var entries: [Entry] = [] {
        didSet {
            var next = State()
            next.requests = entries.map(\.request)
            next.needsTouch = entries.first?.isHeld ?? false
            guard next != state else { return }
            state = next
            onChange?()
        }
    }
    /// Taken off the list to be started, and not known to run yet. The file still has it.
    private struct Taken {
        var request: WaitingRequest
        /// No touch: the one before it ended as done.
        var byItself: Bool
        /// What was started for it; `nil` while the owner chooses between skills.
        var run: Run?
    }

    private var starting: Taken?
    /// The owner said No in the run that goes on.
    private var saidNo = false
    private var isLoaded = false
    /// The file does not hold what is true.
    private var isUnsaved = false

    /// `isInFront`: whether Jarvis is what the owner sees. `ask`: starts these words as Ask does
    /// (`AskDesk.ask`), without asking the owner anything; returns whether something runs now.
    public convenience init(center: TaskCenter, isInFront: @escaping @MainActor () -> Bool,
                            ask: @escaping @MainActor (String, UnaskedRun?) -> Bool) {
        self.init(center: center, files: DiskFiles(), isInFront: isInFront, ask: ask)
    }

    init(center: TaskCenter, files: any FileLayer, isInFront: @escaping @MainActor () -> Bool,
         ask: @escaping @MainActor (String, UnaskedRun?) -> Bool) {
        self.center = center
        store = WaitingRequestStore(fileURL: center.coordinator.paths.waitingRequests, files: files)
        self.isInFront = isInFront
        self.ask = ask
        center.observe { [weak self] in self?.heard($0) }
    }

    // MARK: - After a restart

    /// Reads what an earlier launch left, once. All of it waits for a touch. While the file cannot
    /// be read (before the first unlock after a restart) the next call tries again.
    public func load() async {
        guard !isLoaded else { return }
        let store = store
        take(await Task.detached(priority: .userInitiated) { store.read() }.value)
    }

    private func take(_ read: StoredFileRead<[WaitingRequest]>) {
        guard !isLoaded, read.mayWrite else { return }
        isLoaded = true
        entries = read.value(or: []).prefix(Self.most).map { Entry(request: $0, isHeld: true) } + entries
    }

    // MARK: - What the owner does

    /// Puts `text` at the end of the list.
    public func add(_ text: String) throws(Problem) {
        let words = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if let refusal = TaskCenter.refusal(ofWords: words) { throw .words(refusal) }
        if !isLoaded { take(store.read()) }
        guard !state.isFull else { throw .full }
        try change { $0.append(Entry(request: WaitingRequest(text: words), isHeld: false)) }
    }

    public func remove(_ id: WaitingRequest.ID) throws(Problem) {
        try change { $0.removeAll { $0.request.id == id } }
    }

    /// "Go on with the next one": takes the first request off the list and returns its words. The
    /// caller asks for them as for typed words and says what came of it: `hasStarted` or `putBack`.
    public func takeByTouch() -> String? {
        guard !center.isBusy, starting == nil, !entries.isEmpty else { return nil }
        for i in entries.indices { entries[i].isHeld = false }
        return takeFirst(byItself: false)
    }

    /// Something runs for the request that was taken. (Nothing when none is.)
    public func hasStarted() {
        guard starting != nil, starting?.run == nil else { return }
        if let workflow = center.workflow {
            starting?.run = .workflow(workflow.runId)
            // One without a task in it was announced while it started.
            if center.runningOrigin != nil { began() }
        } else if let session = center.session {
            starting?.run = .task(session.id)
        } else {
            cameToNothing()
        }
    }

    /// Nothing came of the request that was taken: it is the next one again, with a touch. (Nothing
    /// when none is.)
    public func putBack() {
        if starting?.run == nil { cameToNothing() }
    }

    private func cameToNothing() {
        guard let request = starting?.request else { return }
        starting = nil
        entries.insert(Entry(request: request, isHeld: true), at: 0)
        hold()
    }

    /// Tries once more to save the list, when it could not be saved.
    public func saveAgain() {
        if isUnsaved { save() }
    }

    // MARK: - What runs

    private func heard(_ event: TaskCenter.Event) {
        switch event {
        case .sessionStarted(let session):
            if session.origin.workflow == nil { saidNo = false }
        case .workflowStarted(let slot):
            saidNo = false
            if starting?.run == .workflow(slot.runId) { began() }
        case .session(let session, .update(let update)):
            switch update {
            case .started:
                if starting?.run == .task(session.id) { began() }
            case .effectCompleted(.confirm, event: .userDecision(approved: false, _)):
                saidNo = true
            default:
                break
            }
        case .session:
            break
        case .sessionFinished(let session, let outcome):
            // A workflow's step: the workflow goes on, and its own end counts.
            guard session.origin.workflow == nil else { return }
            // It never began.
            if starting?.run == .task(session.id) { return cameToNothing() }
            ended(asDone: outcome.outcome.status == .success)
        case .workflowFinished(_, let outcome):
            ended(asDone: outcome.status == .succeeded)
        case .sessionRefused(let session, _):
            if starting?.run == .task(session.id) { cameToNothing() } else { hold() }
        case .workflowRefused(let slot, _):
            if starting?.run == .workflow(slot.runId) { cameToNothing() } else { hold() }
        }
    }

    /// The request that was taken runs: it is in the history from here on, not in the list.
    private func began() {
        starting = nil
        save()
    }

    private func ended(asDone done: Bool) {
        guard !entries.isEmpty else { return }
        // (Stop can come when the result is there and Jarvis is on its way to the front with it.)
        guard done, !saidNo, !center.wasStopped else { return hold() }
        // Everybody hears of this end before the next start.
        Task { @MainActor [weak self] in self?.startNext() }
    }

    private func startNext() {
        // Something else took the slot meanwhile (a schedule, a paired device): how that ends decides.
        guard !center.isBusy, starting == nil, let first = entries.first, !first.isHeld else { return }
        if ask(takeFirst(byItself: true), isInFront() ? nil : .next) { hasStarted() } else { putBack() }
    }

    private func takeFirst(byItself: Bool) -> String {
        let request = entries.removeFirst().request
        starting = Taken(request: request, byItself: byItself)
        return request.text
    }

    private func hold() {
        for i in entries.indices where !entries[i].isHeld { entries[i].isHeld = true }
    }

    // MARK: - The file

    /// Changes the list and its file, or neither.
    private func change(_ body: (inout [Entry]) -> Void) throws(Problem) {
        var next = entries
        body(&next)
        guard next != entries else { return }
        do {
            // A file that cannot be read may hold the owner's list: it is not written over.
            if !isLoaded { try StoredFile.requireWritable(store.read(), store.fileURL) }
            try store.write(onFile(next))
        } catch {
            throw .unsaved(StoredFile.describe(error))
        }
        isUnsaved = false
        entries = next
    }

    private func save() {
        do {
            try store.write(onFile(entries))
            isUnsaved = false
        } catch {
            isUnsaved = true
        }
    }

    private func onFile(_ entries: [Entry]) -> [WaitingRequest] {
        ((starting.map { [$0.request] } ?? []) + entries.map(\.request)).filter { !$0.isPrivate }
    }
}

/// The waiting requests in one protected file. Follows the store rules (`StoredFileRead`).
struct WaitingRequestStore: Sendable {
    let fileURL: URL
    let files: any FileLayer

    func read() -> StoredFileRead<[WaitingRequest]> {
        StoredFile.read(fileURL, files: files) { try JSONDecoder().decode([WaitingRequest].self, from: $0) }
    }

    func write(_ requests: [WaitingRequest]) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        try StoredFile.write(try encoder.encode(requests), to: fileURL, files: files)
    }
}
