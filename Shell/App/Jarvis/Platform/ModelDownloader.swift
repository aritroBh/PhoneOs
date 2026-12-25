import Darwin
import Foundation
import Network
import Synchronization
import JarvisKit

// What the models need and only a phone has: downloads that go on without Jarvis, the kind of
// network, how much memory iOS allows, and how hot the phone is. The rest (what to fetch, what is reported,
// whether a file is the right one) is in JarvisKit and tested there: `ModelLibrary`,
// `ModelDownloadSession`. Mac-only: not compiled on Linux.

/// The background session that fetches model files.
///
/// iOS carries its downloads out in a process of its own: they go on while Jarvis is suspended
/// and after iOS ended it. When all are done iOS wakes Jarvis (`JarvisAppDelegate`), which
/// checks the file. Closing Jarvis in the app switcher ends them; the next launch asks again
/// for what is missing (`ModelLibrary.start`). How many pieces run at a time is the library's
/// to say (`ModelLibrary.piecesAtOnce`).
enum ModelDownloader {
    /// iOS finds the downloads again by this name: it stays the same for ever.
    static let sessionName = (Bundle.main.bundleIdentifier ?? "jarvis") + ".models"

    static func session(files: ModelFiles) -> ModelDownloadSession {
        let configuration = URLSessionConfiguration.background(withIdentifier: sessionName)
        // The owner waits for it: now, not when iOS finds a good moment. (Of what is asked for
        // while Jarvis is in the background iOS decides that itself, whatever this says.)
        configuration.isDiscretionary = false
        configuration.sessionSendsLaunchEvents = true
        ModelDownloadSession.keepPrivate(configuration)
        return ModelDownloadSession(files: files, configuration: configuration)
    }
}

/// The phone's network, as iOS reports it.
final class PhoneNetwork: ModelNetworkReading {
    private struct State {
        /// `nil` until the first report.
        var now: ModelNetwork?
        var waiting: [CheckedContinuation<ModelNetwork, Never>] = []
    }

    private let state = Mutex(State())
    private let monitor = NWPathMonitor()
    private let stream: AsyncStream<ModelNetwork>
    private let sink: AsyncStream<ModelNetwork>.Continuation

    init() {
        (stream, sink) = AsyncStream.makeStream(of: ModelNetwork.self, bufferingPolicy: .bufferingNewest(1))
        monitor.pathUpdateHandler = { [weak self] path in self?.changed(Self.kind(of: path)) }
        // The first report comes at once.
        monitor.start(queue: DispatchQueue(label: "jarvis.models.network"))
    }

    deinit { monitor.cancel() }

    private static func kind(of path: NWPath) -> ModelNetwork {
        ModelNetwork(isSatisfied: path.status == .satisfied, isExpensive: path.isExpensive, isConstrained: path.isConstrained,
                     usesCellular: path.usesInterfaceType(.cellular),
                     usesWiFiOrCable: path.usesInterfaceType(.wifi) || path.usesInterfaceType(.wiredEthernet))
    }

    private func changed(_ network: ModelNetwork) {
        let waiting = state.withLock { s -> [CheckedContinuation<ModelNetwork, Never>] in
            s.now = network
            defer { s.waiting = [] }
            return s.waiting
        }
        waiting.forEach { $0.resume(returning: network) }
        sink.yield(network)
    }

    func current() async -> ModelNetwork {
        await withCheckedContinuation { continuation in
            let known = state.withLock { s -> ModelNetwork? in
                if s.now == nil { s.waiting.append(continuation) }
                return s.now
            }
            if let known { continuation.resume(returning: known) }
        }
    }

    func changes() -> AsyncStream<ModelNetwork> { stream }
}

/// How much memory iOS lets this process have before it ends it. Behind another app it is the
/// same, by other people's measurements (docs/research/iphone/memory.md).
struct ProcessMemory: ModelMemoryReading {
    func availableBytes() -> Int64? { read()?.left }

    func limitBytes() -> Int64? { read().map { $0.used + $0.left } }

    /// What it has now and what it may still take.
    private func read() -> (used: Int64, left: Int64)? {
        #if targetEnvironment(simulator)
        // No limit there. (It says that 0 is left, which on a phone means what it says.)
        return nil
        #else
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
        let result = withUnsafeMutablePointer(to: &info) { pointer in
            pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return nil }
        return (Int64(clamping: info.phys_footprint), Int64(clamping: info.limit_bytes_remaining))
        #endif
    }
}

extension PhoneHeat {
    /// Posted, on any thread, when iOS changes its mind.
    static let changed = ProcessInfo.thermalStateDidChangeNotification

    static var now: PhoneHeat {
        switch ProcessInfo.processInfo.thermalState {
        case .nominal: .nominal
        case .fair: .fair
        case .serious: .serious
        case .critical: .critical
        // A step this version does not know: iOS had something to say, and full speed is the wrong answer.
        @unknown default: .serious
        }
    }
}
