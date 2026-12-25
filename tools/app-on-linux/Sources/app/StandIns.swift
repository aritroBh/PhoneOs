import Foundation
import JarvisCore
import JarvisKit
import Synchronization
import UIKit
import UserNotifications

// The app's own adapters to Apple's frameworks (Shell/App/Jarvis/Platform, Playground, Intents),
// as the app model sees them. In playground mode, where the drawings are counted, the model takes
// JarvisKit's simulated ones; these are there so that it compiles, and for the look at the start of
// the app itself.

// MARK: Keychain, notifications

enum KeychainService { static let remote = "remote", controller = "controller", runner = "runner" }

/// Empty, and counts how often it was asked: on a phone each time is a call to another process.
struct KeychainSecretStore: SecretStore {
    static let asked = Mutex(0)
    var service = KeychainService.remote
    func read(_ key: String) throws -> String? { count(nil) }
    func write(_ key: String, _ value: String) throws { count(()) }
    func delete(_ key: String) throws { count(()) }

    private func count<T>(_ answer: T) -> T {
        Self.asked.withLock { $0 += 1 }
        return answer
    }
}

/// Nobody can be asked here, as on a phone without a passcode.
struct SystemOwnerCheck: OwnerCheckPort {
    var hasPasscode: Bool { false }
    func isOwner(_ reason: String) async -> Bool { false }
}

struct PlaygroundOwnerCheck: OwnerCheckPort {
    var refuses: Bool
    var hasPasscode: Bool { refuses }
    func isOwner(_ reason: String) async -> Bool { false }
}

struct SecureRandomSource: RandomSource {
    func bytes(count: Int) throws -> Data { try GeneratorRandomSource().bytes(count: count) }
}

struct UserNotificationWorkflowNotifier: WorkflowNotifier { func post(_ note: WorkflowNote, workflow: String) async throws {} }

/// No page of iOS to come up: a phone without a passcode.
typealias SystemOwnerCheck = PhoneWithoutPasscode

struct PlaygroundOwnerCheck: OwnerCheckPort {
    var refuses: Bool
    var hasPasscode: Bool { refuses }
    func isOwner(_ reason: String) async -> Bool { false }
}

struct UnlockNotifier: OwnerAttention {
    func awaitUnlock(reason: String, waitedMs: UInt64) async {}
    func unlockWaitEnded() async {}
    func awaitOwner(need: OwnerNeed, waitedMs: UInt64) async {}
    func ownerWaitEnded() async {}
}

enum NotificationPermission {
    static func current() async -> NotificationAccess { .allowed }
    static func request() async -> NotificationAccess { .allowed }
}

final class NoticeTaps: UNUserNotificationCenterDelegate {
    init(opened: @escaping @MainActor () -> Void, stopped: @escaping @MainActor (_ run: String) -> Void) {}
}

// MARK: Voice, background, Live Activity

enum VoiceAdapters {
    static func ports(audio: AudioSessionCoordinator) -> VoicePorts {
        ScriptedVoice.ports(wakeLines: [], recognizerLines: [], delay: .seconds(1))
    }
    static var isAuthorized: Bool { false }
    static func authorize() async -> Bool { false }
    static func readiness() -> VoiceReadiness { .notAsked }
}

func SystemAudioSession() -> SimulatedAudioSession { SimulatedAudioSession() }
@MainActor func SystemBackgroundTime() -> SimulatedBackgroundTime { SimulatedBackgroundTime() }
struct SystemNotices: NoticePort {
    static func announceStop() {}
    func post(_ notice: OwnerNotice, after delay: Duration, stops run: String?) async {}
    func takeBack(_ notice: OwnerNotice) async {}
    func remove(_ notice: OwnerNotice) async {}
    func showsBanners() async -> Bool { true }
}

struct SystemRunActivity: RunActivityPort {
    static var up: Int { 0 }
    func removeAll() async {}
    func start(run: String, since: Date, _ state: RunActivityState, staleAfter: Duration) async throws {}
    func update(_ state: RunActivityState, staleAfter: Duration) async {}
    func end(_ state: RunActivityState, dismissAfter: Duration) async {}
}

struct StopRunIntent {
    var run: String
    func perform() async throws -> Bool { false }
}

enum AskTarget { case type, talk }

// MARK: Remote control, Jarvis's own runner

final class NetworkRemoteTransport: RemoteTransport {
    private let inner = InMemoryRemoteTransport()
    func start(port: UInt16?) -> AsyncStream<RemoteTransportEvent> { inner.start(port: port) }
    func send(_ bytes: Data, to connection: UInt64) { inner.send(bytes, to: connection) }
    func consumed(_ count: Int, on connection: UInt64) { inner.consumed(count, on: connection) }
    func close(_ connection: UInt64) { inner.close(connection) }
    func stop() { inner.stop() }
}

struct NetworkRemoteDialer: RemoteDialer {
    func dial(_ address: RemotePhoneAddress) async throws -> any RemoteConnection { throw CancellationError() }
}

struct NWRunnerConnector: RunnerConnector {
    func connect() async throws -> any RunnerByteStream { throw RunnerStreamClosed() }
}

// MARK: Models on the phone

enum ModelDownloader {
    static func session(files: ModelFiles) -> ModelDownloadSession { ModelDownloadSession(files: files, configuration: .ephemeral) }
}

struct PhoneNetwork: ModelNetworkReading {
    func current() async -> ModelNetwork { .open }
    func changes() -> AsyncStream<ModelNetwork> { AsyncStream { _ in } }
}

extension PhoneHeat {
    static let changed = Notification.Name("thermalStateDidChange")
    static var now: PhoneHeat { .nominal }
}

struct ProcessMemory: ModelMemoryReading {
    func availableBytes() -> Int64? { nil }
    func limitBytes() -> Int64? { nil }
}

struct AppleModel: AppleModelSource {
    func availability() -> AppleModelAvailability { .notSupported }
    func makeProvider() -> any ModelProvider { fatalError("Apple's model is not on this computer") }
}

/// Foundation has these on Apple's systems only.
extension URL {
    func startAccessingSecurityScopedResource() -> Bool { true }
    func stopAccessingSecurityScopedResource() {}
}

struct NSFileAccessIntent { static func readingIntent(with url: URL) -> NSFileAccessIntent { NSFileAccessIntent() } }

final class NSFileCoordinator {
    func coordinate(with intents: [NSFileAccessIntent], queue: OperationQueue, byAccessor accessor: @escaping @Sendable ((any Error)?) -> Void) {
        accessor(nil)
    }
}

// MARK: Setup, native tools

@MainActor enum NativeToolAdapters { static func ports() -> NativePorts { InMemoryNativePhone().ports } }

enum PhoneReadings {
    static func isLocalNetworkRefused(at address: String) async -> Bool { false }
    static func room() -> PhoneRoom { PhoneRoom(freeStorage: nil, memoryLimit: nil) }
    static func background() -> BackgroundReadiness { .possible }
}

enum InstallationReminders { static func plan(_ reminders: [Installation.Reminder]) async {} }

// MARK: What lies over the screen

@MainActor enum Presented {
    static var isQuestion: Bool { false }
    static var count: Int { 0 }
}

// MARK: The owner's check

final class SystemOwnerCheck: OwnerCheckPort {
    var hasPasscode: Bool { false }
    func isOwner(_ reason: String) async -> Bool { true }
}

struct PlaygroundOwnerCheck: OwnerCheckPort {
    var refuses: Bool
    var hasPasscode: Bool { refuses }
    func isOwner(_ reason: String) async -> Bool { false }
}

// MARK: The phone test

@MainActor
final class PhoneTestDevice: PhoneTestFacts, PhoneTestScreen {
    static let meters = PhoneTestMeters(memory: { PhoneTestMemory(free: nil, used: 0) }, heat: { .nominal })
    func installation() async -> [PhoneTestReading] { [] }
    func chip() -> [PhoneTestReading] { [] }
    func memoryLimits() -> [PhoneTestReading] { [] }
    func heldShare(for duration: Duration) async -> Double? { nil }
    var scene: AppScene { .front }
    var isUnlocked: Bool { true }
    var isCaptured: Bool { false }
    var brightness = 1.0
    func stayAwake(_ on: Bool) {}
    var battery: Double? { nil }
    var isCharging: Bool { true }
}

@MainActor
final class PhoneTestNotifications: PhoneTestNotices {
    static func removeCall() {}
    func ask() async {}
    func showBanner() async throws(PhoneTestProblem) { throw .notAllowed }
    func removeBanner() async {}
    func call(_ reason: PhoneTestCall) async {}
}

@MainActor
final class PhoneTestExitCounter: PhoneTestExits {
    init(news: @escaping @MainActor @Sendable () -> Void) {}
    func counts() async -> PhoneTestExitCounts? { nil }
}

// MARK: The playground's states

struct GalleryStates {
    var regularTabs: Bool
    var demoSlow = false
    var ownerRefuses = false
    var startsSoon = false
    var demoPictures = false
    var ownerRefuses = false

    init(arguments: [String]) { regularTabs = arguments.contains("-jarvis-regular-tabs") }

    var demoDelay: Duration { .milliseconds(20) }
    func demoLockedPolls(startsLocked: Bool) -> Int { 0 }
    var demoOwnerLooks: Int { 0 }
    var demoPicture: DemoPhone.Picture? { nil }
    func seed(_ paths: JarvisPaths) {}
}
