import BackgroundTasks
import Foundation
import MetricKit
import UIKit
import UserNotifications
import JarvisCore
import JarvisKit

// The parts of the phone test that only an iPhone has (JarvisKit's PhoneTestPorts.swift). They
// read, show and count; what it means is decided in JarvisKit and tested there. Mac-only: not
// compiled on Linux.

/// This iPhone, this installation, and the screen.
@MainActor
final class PhoneTestDevice: PhoneTestFacts, PhoneTestScreen {
    private let display = UIKitAwayDisplay()

    private var profile: Data? {
        Bundle.main.url(forResource: ProvisioningProfile.name, withExtension: ProvisioningProfile.type).flatMap { try? Data(contentsOf: $0) }
    }

    // MARK: Facts

    func installation() async -> [PhoneTestReading] {
        let system = ProcessInfo.processInfo.operatingSystemVersion
        let patch = system.patchVersion > 0 ? ".\(system.patchVersion)" : ""
        #if DEBUG
        let isRelease = false
        #else
        let isRelease = true
        #endif
        let jarvis = JarvisBuild(info: Bundle.main.infoDictionary)
        let extensions = Bundle.main.builtInPlugInsURL.flatMap { try? FileManager.default.contentsOfDirectory(atPath: $0.path) } ?? []
        return [
            PhoneTestReading("model", version: Self.text("hw.machine")),
            PhoneTestReading("ios", version: "\(system.majorVersion).\(system.minorVersion)\(patch)"),
            PhoneTestReading("build", version: Self.text("kern.osversion")),
            PhoneTestReading("jarvis", version: jarvis.version),
            // Which defaults this build has: the reader's advice is about them.
            PhoneTestReading("commit", version: jarvis.commit),
            PhoneTestReading("release", isRelease),
            // With Xcode attached iOS's limits are off, and half of the answers mean nothing.
            PhoneTestReading("debugger", Self.isDebugged),
            PhoneTestReading("low_power", ProcessInfo.processInfo.isLowPowerModeEnabled),
        ] + PhoneTestInstallation.signing(JarvisBundleFacts(app: .main, builtIdIn: .main), profile: profile, now: Date()) + [
            PhoneTestReading("keychain", Self.keychainWorks),
            PhoneTestReading("extension", extensions.contains { $0.hasSuffix(".appex") }),
            PhoneTestReading("notifications", Self.word(await NotificationPermission.current())),
        ]
    }

    func chip() -> [PhoneTestReading] {
        // Whether iOS would lend an app the graphics chip behind another one, for a task the owner
        // started (Apple asks for an entitlement of its own for that; Jarvis has none).
        PhoneTestInstallation.chip(engine: localModelsBuiltIn())
            + [PhoneTestReading("gpu_behind", BGTaskScheduler.supportedResources.contains(.gpu))]
    }

    func memoryLimits() -> [PhoneTestReading] { PhoneTestInstallation.memoryLimits(profile: profile) }
    func heldShare(for duration: Duration) async -> Double? { await PhoneTestFixedLoad.heldShare(for: duration) }

    private static func word(_ access: NotificationAccess) -> PhoneTestWord {
        switch access {
        case .allowed: "allowed"
        case .denied: "denied"
        case .notDetermined: "not_asked"
        case .unknown: "unknown"
        }
    }

    /// Something is written and read back, under a name of its own.
    private static var keychainWorks: Bool {
        let store = KeychainSecretStore(service: KeychainService.runner + ".phone-test")
        let name = "phone-test", value = "works"
        guard (try? store.write(name, value)) != nil else { return false }
        defer { try? store.delete(name) }
        return (try? store.read(name)) == value
    }

    private static func text(_ name: String) -> String {
        var size = 0
        guard sysctlbyname(name, nil, &size, nil, 0) == 0, size > 0 else { return "" }
        var bytes = [UInt8](repeating: 0, count: size)
        guard sysctlbyname(name, &bytes, &size, nil, 0) == 0 else { return "" }
        return String(decoding: bytes.prefix { $0 != 0 }, as: UTF8.self)
    }

    private static var isDebugged: Bool {
        var name: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        var info = kinfo_proc()
        var size = MemoryLayout<kinfo_proc>.stride
        guard sysctl(&name, UInt32(name.count), &info, &size, nil, 0) == 0 else { return false }
        return info.kp_proc.p_flag & P_TRACED != 0
    }

    // MARK: Screen

    var scene: AppScene {
        switch UIApplication.shared.applicationState {
        case .active: .front
        case .inactive: .covered
        case .background: .background
        @unknown default: .covered
        }
    }

    var isUnlocked: Bool { UIApplication.shared.isProtectedDataAvailable }

    var isCaptured: Bool {
        UIApplication.shared.connectedScenes.contains { ($0 as? UIWindowScene)?.screen.isCaptured == true }
    }

    var brightness: Double {
        get { display.brightness }
        set { display.brightness = newValue }
    }

    func stayAwake(_ on: Bool) {
        display.isIdleTimerDisabled = on
        // Without this iOS does not say how full the battery is.
        UIDevice.current.isBatteryMonitoringEnabled = on
    }

    var battery: Double? {
        let level = UIDevice.current.batteryLevel
        return level < 0 ? nil : Double(level)
    }

    var isCharging: Bool { [.charging, .full].contains(UIDevice.current.batteryState) }

    // MARK: At any moment, from any thread

    static let meters = PhoneTestMeters(
        memory: {
            guard let limit = ProcessMemory().limitBytes(), let left = ProcessMemory().availableBytes() else {
                return PhoneTestMemory(free: nil, used: 0)
            }
            return PhoneTestMemory(free: UInt64(max(0, left)), used: UInt64(max(0, limit - left)))
        },
        heat: {
            switch ProcessInfo.processInfo.thermalState {
            case .nominal: .nominal
            case .fair: .fair
            case .serious: .serious
            case .critical: .critical
            @unknown default: .critical
            }
        }
    )
}

/// The test's notifications. Without the owner's permission none is posted.
@MainActor
final class PhoneTestNotifications: PhoneTestNotices {
    private static let bannerID = "jarvis.phone-test.banner"
    private static let callID = "jarvis.phone-test.call"

    func ask() async { _ = await NotificationPermission.request() }

    func showBanner() async throws(PhoneTestProblem) {
        guard await NotificationPermission.current() == .allowed else { throw .notAllowed }
        guard await Self.post(Self.bannerID, "A banner for the test. Leave it alone.") else { throw .failed }
    }

    func removeBanner() async { Self.remove(Self.bannerID) }

    func call(_ reason: PhoneTestCall) async {
        guard await NotificationPermission.current() == .allowed else { return }
        _ = await Self.post(Self.callID, reason.text)
    }

    /// The owner is back.
    static func removeCall() { remove(callID) }

    private static func post(_ identifier: String, _ text: String) async -> Bool {
        let content = UNMutableNotificationContent()
        content.title = PhoneTestCall.title
        content.body = text
        content.sound = .default
        do {
            try await UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: identifier, content: content, trigger: nil))
            return true
        } catch {
            return false
        }
    }

    private static func remove(_ identifier: String) {
        UNUserNotificationCenter.current().removePendingNotificationRequests(withIdentifiers: [identifier])
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [identifier])
    }
}

/// What iOS counts about the ends of this app. It counts from the first launch that asks, and says
/// it once a day at most, so Jarvis asks at every launch.
final class PhoneTestExitCounter: NSObject, PhoneTestExits, MXMetricManagerSubscriber {
    /// iOS has said something new.
    private let news: @MainActor @Sendable () -> Void

    init(news: @escaping @MainActor @Sendable () -> Void) {
        self.news = news
        super.init()
        MXMetricManager.shared.add(self)
    }

    // iOS calls these on a queue of its own.
    nonisolated func didReceive(_ payloads: [MXMetricPayload]) { tell() }
    nonisolated func didReceive(_ payloads: [MXDiagnosticPayload]) { tell() }

    private nonisolated func tell() {
        let news = news
        Task { @MainActor in news() }
    }

    func counts() async -> PhoneTestExitCounts? {
        let days = MXMetricManager.shared.pastPayloads, reports = MXMetricManager.shared.pastDiagnosticPayloads
        guard !days.isEmpty || !reports.isEmpty else { return nil }
        var counts = PhoneTestExitCounts()
        for exits in days.compactMap(\.applicationExitMetrics) {
            let behind = exits.backgroundExitData, front = exits.foregroundExitData
            counts.processor += behind.cumulativeCPUResourceLimitExitCount
            counts.memoryLimit += behind.cumulativeMemoryResourceLimitExitCount + front.cumulativeMemoryResourceLimitExitCount
            counts.memoryPressure += behind.cumulativeMemoryPressureExitCount
            counts.hung += behind.cumulativeAppWatchdogExitCount + front.cumulativeAppWatchdogExitCount
                + behind.cumulativeSuspendedWithLockedFileExitCount + behind.cumulativeBackgroundTaskAssertionTimeoutExitCount
            counts.crashed += behind.cumulativeBadAccessExitCount + behind.cumulativeAbnormalExitCount + behind.cumulativeIllegalInstructionExitCount
                + front.cumulativeBadAccessExitCount + front.cumulativeAbnormalExitCount + front.cumulativeIllegalInstructionExitCount
            counts.ordinary += behind.cumulativeNormalAppExitCount + front.cumulativeNormalAppExitCount
        }
        counts.processorReports = reports.reduce(0) { $0 + ($1.cpuExceptionDiagnostics?.count ?? 0) }
        return counts
    }
}
