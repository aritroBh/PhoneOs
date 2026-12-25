import Foundation
import Synchronization

/// What one end of the runner's connection can prove itself with: one of the two keys at least.
public struct RunnerKeys: Sendable, Equatable {
    /// The key both apps keep.
    public let lasting: Redacted<Data>?
    /// The key of one start of Jarvis (`LaunchKey`).
    public let launch: Redacted<Data>?

    /// `nil` when there is neither.
    public init?(lasting: Redacted<Data>? = nil, launch: Redacted<Data>? = nil) {
        guard lasting != nil || launch != nil else { return nil }
        self.lasting = lasting
        self.launch = launch
    }
}

/// Where the Jarvis app gets the 32-byte keys it shares with its runner. A key is a secret: never
/// logged, never in a URL, a file, `UserDefaults` or an error message.
public protocol RunnerKeySource: Sendable {
    /// The keys, or `nil` when there is none to use (the Jarvis runner is then unusable and
    /// the app says so; it never falls back to an unauthenticated runner).
    func runnerKeys() -> RunnerKeys?
    /// The runner proved the launch key, and `key` is the lasting key from now on. Called before
    /// the runner is told, so it must be stored when this returns.
    func keep(_ key: Redacted<Data>)
    /// The runner answered over an authenticated connection: it has the lasting key too, and a
    /// launch key is worth nothing any more.
    func runnerAnswered()
}

/// A fixed lasting key (tests, and the simulator UI test that runs both ends in one process).
public struct FixedRunnerKeySource: RunnerKeySource {
    private let key: Redacted<Data>

    public init(_ key: Data) {
        self.key = Redacted(key)
    }

    public func runnerKeys() -> RunnerKeys? { RunnerKeys(lasting: key) }
    /// Never called: there is no launch key.
    public func keep(_ key: Redacted<Data>) {}
    public func runnerAnswered() {}
}

/// The keys of the runner protocol.
public enum RunnerKey {
    public static let length = 32

    /// A fresh key from `random`.
    public static func generate(_ random: any RandomSource) throws -> Redacted<Data> {
        let key = try random.bytes(count: length)
        guard key.count == length else { throw RunnerKeyError.wrongLength }
        return Redacted(key)
    }

    /// As it stands in a secret store and in a launch environment: base64.
    static func text(_ key: Redacted<Data>) -> String { key.reveal().base64EncodedString() }

    static func fromText(_ text: String) throws -> Redacted<Data> {
        guard let key = Data(base64Encoded: text), key.count == length else { throw RunnerKeyError.wrongLength }
        return Redacted(key)
    }
}

public enum RunnerKeyError: Error, Equatable, CustomStringConvertible {
    /// A provisioned key is not 32 bytes of base64 (its value is never repeated here).
    case wrongLength

    public var description: String {
        switch self {
        case .wrongLength: "the runner key is not 32 bytes"
        }
    }
}

/// The key the runner makes for one start of Jarvis and hands over in its launch environment.
///
/// XCTest writes every launch down with its environment: on the Mac when Xcode started the
/// runner, perhaps in the iPhone's log otherwise. So this key must be worth nothing by the time
/// somebody reads that. It is good for one handshake, out of which both ends get the key they
/// keep; and when that handshake does not come, for `lifetime`. It is never stored.
struct LaunchKey: Sendable, Equatable {
    /// Jarvis looks for its runner as soon as it is in front. Ten minutes leave time for an owner
    /// who has to answer something else first; a runner goes on for days.
    static let lifetime: Duration = .seconds(600)

    private let key: Redacted<Data>
    private let sinceMs: UInt64

    init(_ key: Redacted<Data>, nowMs: UInt64) {
        self.key = key
        sinceMs = nowMs
    }

    /// The key, while it is good.
    func value(nowMs: UInt64) -> Redacted<Data>? {
        nowMs &- min(nowMs, sinceMs) < Self.lifetime.wholeMilliseconds ? key : nil
    }
}

/// How the two apps come to one key (`docs/JARVIS-RUNNER.md`, 4b; not tried on an iPhone, R2).
///
/// The runner makes a `LaunchKey` and starts the Jarvis app with it in the launch environment
/// (`JARVIS_RUNNER_KEY`, base64) when Jarvis does not have the lasting key (`RunnerHost`). XCUITest
/// can set a launched app's environment; another app cannot. Jarvis holds that key in memory until
/// the runner has answered. The lasting key that comes out of the first handshake goes into its
/// secret store (the Keychain, this device only) before the runner is told, so a later launch by
/// the owner (no environment) finds it.
///
/// Why not a shared Keychain group or App Group: whether a free Apple ID can give the app
/// and the UI-test runner bundle one is a device fact not checked yet; this needs neither.
///
/// When the store cannot keep the key (a signature without the right to a Keychain, as in an
/// unsigned simulator build), Jarvis works with the runner until it is closed, and "Open Jarvis"
/// on the runner's screen gives it a new one.
public struct ProvisionedRunnerKeySource: RunnerKeySource {
    /// The launch-environment variable the runner sets.
    public static let environmentVariable = "JARVIS_RUNNER_KEY"
    /// The secret-store entry of the lasting key.
    public static let secretKey = "jarvis-runner-key"

    /// What this process has, shared by all copies of the source.
    private final class Held: Sendable {
        struct Keys {
            /// Also here because the store may not be able to keep it.
            var lasting: Redacted<Data>?
            var launch: LaunchKey?
        }
        let keys = Mutex(Keys())
    }

    private let store: any SecretStore
    private let clock: @Sendable () -> UInt64
    private let held = Held()

    /// `clock`: the uptime clock (tests pass their own).
    public init(store: any SecretStore, clock: @escaping @Sendable () -> UInt64 = RunnerUptimeClock.nowMs) {
        self.store = store
        self.clock = clock
    }

    /// Takes the key of this launch from the launch environment when there is one. Returns
    /// whether there was. A lasting key stays beside it: an environment from an older start must
    /// not take it away. A malformed value is refused and reported without its content.
    @discardableResult
    public func adopt(environment: [String: String]) throws -> Bool {
        guard let text = environment[Self.environmentVariable] else { return false }
        let key = LaunchKey(try RunnerKey.fromText(text), nowMs: clock())
        held.keys.withLock { $0.launch = key }
        return true
    }

    /// A store that does not answer, or that holds something else, is one without a key: the
    /// runner gives Jarvis a new one, and until then there is none.
    public func runnerKeys() -> RunnerKeys? {
        let (lasting, launch) = held.keys.withLock { ($0.lasting, $0.launch?.value(nowMs: clock())) }
        let stored = lasting == nil ? try? store.read(Self.secretKey).map(RunnerKey.fromText) : nil
        return RunnerKeys(lasting: lasting ?? stored, launch: launch)
    }

    public func keep(_ key: Redacted<Data>) {
        held.keys.withLock { $0.lasting = key }
        try? store.write(Self.secretKey, RunnerKey.text(key))
    }

    public func runnerAnswered() {
        held.keys.withLock { $0.launch = nil }
    }

    /// The launch environment entry for `key` (the runner side).
    public static func environment(for key: Redacted<Data>) -> [String: String] {
        [environmentVariable: RunnerKey.text(key)]
    }
}
