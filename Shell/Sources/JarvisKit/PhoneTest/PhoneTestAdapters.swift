import Foundation
import JarvisCore

// The ports that need no iPhone to be written: they stand on what Jarvis uses anyway, so that the
// test measures that and not a copy. The rest is in the app (App/Jarvis/PhoneTest).

/// Apple's model through the provider tasks use.
@MainActor
public final class PhoneTestApple: PhoneTestAppleModel {
    private let source: any AppleModelSource

    public init(_ source: any AppleModelSource) { self.source = source }

    public func state() async -> (word: PhoneTestWord, plannedTokens: Int?) {
        let word: PhoneTestWord = switch source.availability() {
        case .available: "available"
        case .notSupported: "not_supported"
        case .switchedOff: "switched_off"
        case .notReady: "not_ready"
        case .other: "other"
        }
        return (word, word == "available" ? Int(source.makeProvider().capabilities.contextTokens) : nil)
    }

    public func ask() async -> PhoneTestWord {
        let request = ModelRequest(
            system: "You answer with one word.", user: "Which of these is a colour: chair, green, seven?", image: nil, marks: [],
            maxTokens: 20, grammar: nil, jsonSchema: nil, kind: .text
        )
        do {
            _ = try await source.makeProvider().generate(request)
            return "answered"
        } catch {
            return Self.word(for: error)
        }
    }

    /// The provider says what went wrong in the owner's words; here it becomes a word of the
    /// report again. Anything unknown is only `failed`: its text is not taken over.
    static func word(for error: any Error) -> PhoneTestWord {
        if error is CancellationError { return "stopped" }
        guard case .onDevice(let words)? = error as? ModelError,
              let problem = AppleModelProblem.allCases.first(where: { $0.words == words }) else { return "failed" }
        return switch problem {
        case .tooLong: "too_long"
        case .filtered: "filtered"
        case .refused: "refused"
        case .tooOften: "rate_limited"
        case .missing: "missing"
        case .language: "language"
        case .brokenOff: "broken_off"
        case .timedOut: "timed_out"
        case .busy: "busy"
        }
    }
}

/// The Live Activity a run has, with the test's number as its step.
@MainActor
public final class PhoneTestLiveActivity: PhoneTestActivity {
    private let port: any RunActivityPort
    private let isAllowed: @MainActor () -> Bool

    /// `isAllowed`: the owner's switch for Live Activities in Control.
    public init(_ port: any RunActivityPort, isAllowed: @escaping @MainActor () -> Bool) {
        self.port = port
        self.isAllowed = isAllowed
    }

    public func start() async throws(PhoneTestProblem) {
        guard isAllowed() else { throw .notAllowed }
        do {
            try await port.start(run: PhoneTestRunner.activityRun, since: Date(), state(0), staleAfter: RunActivityController.staleAfter)
        } catch {
            // Off for Jarvis in Settings, or the extension is missing from this installation.
            throw .notAllowed
        }
    }

    public func update(number: Int) async { await port.update(state(number), staleAfter: RunActivityController.staleAfter) }

    public func end() async { await port.end(state(0), dismissAfter: .zero) }

    private func state(_ number: Int) -> RunActivityState {
        RunActivityState(phase: .working, step: number, maxSteps: PhoneTestTimes.Counts.standard.updates)
    }
}

/// What the package and the system say about this installation, as numbers and words.
public enum PhoneTestInstallation {
    /// How the app was signed. `profile`: the provisioning profile in the package, if any.
    public static func signing(_ facts: JarvisBundleFacts, profile: Data?, now: Date) -> [PhoneTestReading] {
        let form: PhoneTestWord = facts.built.isEmpty ? "unknown" : facts.running == facts.built ? "as_built"
            : JarvisBundleIds(facts, runningAs: .app) != nil ? "with_team" : "other"
        let days = profile.flatMap(ProvisioningProfile.end(in:)).map { $0.timeIntervalSince(now) / 86_400 }
        return [PhoneTestReading("id_form", form), PhoneTestReading("days_left", days ?? .nan)]
    }

    /// The limits iOS has for any app of this iPhone (in MB), and whether the profile gives this
    /// one the higher.
    public static func memoryLimits(profile: Data?, system: (String) -> Int? = ProcessorTime.system) -> [PhoneTestReading] {
        let raised = profile.flatMap { ProvisioningProfile.allows("com.apple.developer.kernel.increased-memory-limit", in: $0) }
        return [
            PhoneTestReading("normal_limit_mb", system("kern.max_task_pmem").map(Double.init) ?? .nan),
            PhoneTestReading("raised_limit_mb", system("kern.entitled_max_task_pmem").map(Double.init) ?? .nan),
            raised.map { PhoneTestReading("entitlement", $0) } ?? PhoneTestReading("entitlement", "unknown"),
            // Apps in the background are written to flash instead of ended.
            system("kern.memorystatus_swap_all_apps").map { PhoneTestReading("app_swap", $0 != 0) } ?? PhoneTestReading("app_swap", "unknown"),
        ]
    }

    /// The processor's instructions the engine can use, its cores, and whether this build has an
    /// engine at all.
    public static func chip(engine: Bool, system: (String) -> Int? = ProcessorTime.system) -> [PhoneTestReading] {
        func has(_ name: String) -> Bool { system("hw.optional.arm.\(name)") == 1 }
        return [
            PhoneTestReading("dotprod", has("FEAT_DotProd")), PhoneTestReading("i8mm", has("FEAT_I8MM")),
            PhoneTestReading("sme", has("FEAT_SME")), PhoneTestReading("sme2", has("FEAT_SME2")),
            // The system counts bytes.
            PhoneTestReading("sme_bits", system("hw.optional.arm.sme_max_svl_b").map { Double($0 * 8) } ?? .nan),
            PhoneTestReading("fast_cores", system("hw.perflevel0.physicalcpu").map(Double.init) ?? .nan),
            PhoneTestReading("small_cores", system("hw.perflevel1.physicalcpu").map(Double.init) ?? .nan),
            PhoneTestReading("engine", engine),
        ]
    }
}
