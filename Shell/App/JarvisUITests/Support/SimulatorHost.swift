import Foundation
import LocalAuthentication

/// What only the host can do to a simulator, asked for by a test through a file. The script that
/// runs the tests (`scripts/sim-qa.sh --sign-in-probes`) watches the test runner's temporary
/// folder: a request file holds one fixed word, the answer file its exit status and output.
/// Without the script (a test started from Xcode) nobody answers, and the caller is told so.
enum SimulatorHost {
    /// The words the script knows (`serve_host_requests`).
    enum Request: String {
        /// A face is enrolled, or no longer.
        case enrol, unenrol
        /// The enrolled face looks at the phone, or somebody else does.
        case match
        case noMatch = "no-match"
    }

    /// Longest wait for the script's answer. The script looks for requests five times a second
    /// and each one starts one or two processes; how long that takes on a busy runner is not
    /// measured, so the wait is generous.
    private static let answerWait: TimeInterval = 15

    /// Asks the host for `request` and waits for its answer. Returns what happened, for the
    /// record; the text starts with "host: 0" when the command worked.
    static func ask(_ request: Request) async -> String {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("jarvis-sim-host", isDirectory: true)
        let name = UUID().uuidString
        let file = folder.appendingPathComponent("\(name).request")
        let answer = folder.appendingPathComponent("\(name).answer")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try Data(request.rawValue.utf8).write(to: file, options: .atomic)
        } catch {
            return "no request file could be written: \(error)"
        }
        let deadline = Date().addingTimeInterval(answerWait)
        while Date() < deadline {
            if let text = try? String(contentsOf: answer, encoding: .utf8) {
                try? FileManager.default.removeItem(at: answer)
                return "host: " + text.trimmingCharacters(in: .whitespacesAndNewlines)
            }
            try? await Task.sleep(for: .milliseconds(100))
        }
        try? FileManager.default.removeItem(at: file)
        return "nobody answered within \(Int(answerWait)) s (the tests were not started by sim-qa.sh --sign-in-probes)"
    }
}

/// Face ID on the simulator: enrolment and the answer to a prompt. Both are Darwin notifications
/// inside the simulator (what the Simulator app's Features menu sends). They are asked of the
/// host first and, when the host does not answer, sent from the test process itself.
enum SimulatorFace {
    private static let enrolment = "com.apple.BiometricKit.enrollmentChanged"
    private static let matching = "com.apple.BiometricKit_Sim.pearl.match"
    private static let notMatching = "com.apple.BiometricKit_Sim.pearl.nomatch"

    /// Whether iOS says Face ID can be asked for now, in words.
    static func state() -> String {
        let context = LAContext()
        var problem: NSError?
        let ready = context.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: &problem)
        let why = problem.map { "\($0.domain) \($0.code)" } ?? "no error"
        return "biometrics can be asked for: \(ready) (type \(context.biometryType.rawValue), \(why))"
    }

    static func isEnrolled() -> Bool {
        LAContext().canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil)
    }

    /// Enrols a face (or removes it) and waits until iOS says so. Returns what happened.
    static func setEnrolled(_ enrolled: Bool) async -> String {
        var steps = ["before: \(state())"]
        steps.append(await SimulatorHost.ask(enrolled ? .enrol : .unenrol))
        if await !settles(to: enrolled) {
            steps.append("in process: " + setState(enrolment, enrolled ? 1 : 0) + ", " + post(enrolment))
            _ = await settles(to: enrolled)
        }
        steps.append("after: \(state())")
        return steps.joined(separator: "; ")
    }

    /// Answers the prompt that is up: the enrolled face, or another one.
    static func show(matching match: Bool) async -> String {
        let host = await SimulatorHost.ask(match ? .match : .noMatch)
        if host.hasPrefix("host: 0") { return host }
        return host + "; in process: " + post(match ? matching : notMatching)
    }

    private static func settles(to enrolled: Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(4)
        while Date() < deadline {
            if isEnrolled() == enrolled { return true }
            try? await Task.sleep(for: .milliseconds(200))
        }
        return false
    }

    // The notify calls are looked up by name, as the runner's lock reading does, so nothing
    // here depends on how the SDK exposes notify.h.
    private typealias Register = @convention(c) (UnsafePointer<CChar>?, UnsafeMutablePointer<Int32>?) -> UInt32
    private typealias SetState = @convention(c) (Int32, UInt64) -> UInt32
    private typealias Post = @convention(c) (UnsafePointer<CChar>?) -> UInt32

    private static func symbol(_ name: String) -> UnsafeMutableRawPointer? {
        guard let handle = dlopen(nil, RTLD_NOW) else { return nil }
        return dlsym(handle, name)
    }

    private static func setState(_ name: String, _ value: UInt64) -> String {
        guard let a = symbol("notify_register_check"), let b = symbol("notify_set_state") else { return "no notify calls" }
        var token: Int32 = 0
        let registered = name.withCString { unsafeBitCast(a, to: Register.self)($0, &token) }
        guard registered == 0 else { return "notify_register_check answered \(registered)" }
        return "notify_set_state(\(value)) answered \(unsafeBitCast(b, to: SetState.self)(token, value))"
    }

    private static func post(_ name: String) -> String {
        guard let a = symbol("notify_post") else { return "no notify_post" }
        return "notify_post(\(name)) answered \(name.withCString { unsafeBitCast(a, to: Post.self)($0) })"
    }
}

/// The simulator's processes as the host's process table shows them. A simulator process is an
/// ordinary process of the Mac, so the sheet's owner is the process that was not there before
/// the sheet: found without knowing its name.
enum SimulatorProcesses {
    struct Entry: Hashable, Sendable {
        var pid: Int32
        var path: String
        /// From the bundle the executable lies in; `nil` for a daemon.
        var bundleId: String?

        var name: String { URL(fileURLWithPath: path).lastPathComponent }
        var text: String { "\(name) (\(bundleId ?? "no bundle"), pid \(pid))" }
    }

    /// Every process whose executable is part of a simulator (its system or an installed app).
    /// Empty when the process table cannot be read here.
    static func running() -> [Entry] {
        typealias ListAll = @convention(c) (UnsafeMutableRawPointer?, Int32) -> Int32
        typealias PathOf = @convention(c) (Int32, UnsafeMutableRawPointer?, UInt32) -> Int32
        guard let handle = dlopen(nil, RTLD_NOW),
              let listSymbol = dlsym(handle, "proc_listallpids"),
              let pathSymbol = dlsym(handle, "proc_pidpath") else { return [] }
        let listAll = unsafeBitCast(listSymbol, to: ListAll.self)
        let pathOf = unsafeBitCast(pathSymbol, to: PathOf.self)
        let expected = listAll(nil, 0)
        guard expected > 0 else { return [] }
        // Room for processes that start between the two calls.
        var pids = [Int32](repeating: 0, count: Int(expected) + 256)
        let bytes = Int32(pids.count * MemoryLayout<Int32>.size)
        let found = pids.withUnsafeMutableBytes { listAll($0.baseAddress, bytes) }
        guard found > 0 else { return [] }
        var out: [Entry] = []
        // PROC_PIDPATHINFO_MAXSIZE: four times the longest path.
        let limit = 4 * 1_024
        for pid in pids.prefix(Int(found)) where pid > 0 {
            var buffer = [UInt8](repeating: 0, count: limit)
            let length = buffer.withUnsafeMutableBytes { pathOf(pid, $0.baseAddress, UInt32(limit)) }
            guard length > 0 else { continue }
            let path = String(decoding: buffer.prefix(Int(length)), as: UTF8.self)
            guard path.contains("/RuntimeRoot/") || path.contains("/CoreSimulator/Devices/") else { continue }
            out.append(Entry(pid: pid, path: path, bundleId: bundleId(of: path)))
        }
        return out.sorted { $0.name == $1.name ? $0.pid < $1.pid : $0.name < $1.name }
    }

    /// The identifier of the app or extension bundle `executable` lies in.
    private static func bundleId(of executable: String) -> String? {
        var folder = URL(fileURLWithPath: executable).deletingLastPathComponent()
        while folder.pathComponents.count > 1 {
            if ["app", "appex", "xpc"].contains(folder.pathExtension) {
                let info = NSDictionary(contentsOf: folder.appendingPathComponent("Info.plist"))
                return info?["CFBundleIdentifier"] as? String
            }
            folder.deleteLastPathComponent()
        }
        return nil
    }

    /// Every app bundle the simulator's system holds, by identifier (hidden ones, such as the
    /// services that draw other apps' sheets, too). Empty when its folder cannot be read.
    static func systemApps() -> [String] {
        guard let root = ProcessInfo.processInfo.environment["SIMULATOR_ROOT"] else { return [] }
        var ids: Set<String> = []
        for place in ["Applications", "System/Applications", "System/Library/CoreServices", "System/Library/ViewServices"] {
            let folder = URL(fileURLWithPath: root).appendingPathComponent(place, isDirectory: true)
            let entries = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
            for entry in entries where entry.pathExtension == "app" {
                let info = NSDictionary(contentsOf: entry.appendingPathComponent("Info.plist"))
                if let id = info?["CFBundleIdentifier"] as? String { ids.insert(id) }
            }
        }
        return ids.sorted()
    }
}
