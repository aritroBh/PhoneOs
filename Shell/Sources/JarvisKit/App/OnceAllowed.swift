import Foundation
import JarvisCore

/// Something the owner allowed once and is not asked about again: Jarvis may act in an app, open
/// links to a site, use a tool ("Let Jarvis act in Notes?"). It holds until they take it back.
public struct OnceAllowed: Sendable, Equatable, Identifiable {
    public enum Kind: String, Sendable { case app, site, tool }

    public let kind: Kind
    /// The app's bundle id, the site's host or the tool's name.
    public let name: String
    public var id: String { "\(kind.rawValue).\(name)" }

    public init(kind: Kind, name: String) {
        self.kind = kind
        self.name = name
    }

    /// What the memory has, apps first.
    public static func all(in memory: MemorySnapshot) -> [OnceAllowed] {
        memory.approvedApps.map { OnceAllowed(kind: .app, name: $0) }
            + memory.approvedSites.map { OnceAllowed(kind: .site, name: $0) }
            + memory.approvedTools.map { OnceAllowed(kind: .tool, name: $0) }
    }

    public func title(appName: (String) -> String) -> String {
        switch kind {
        case .app: appName(name)
        case .site: name
        case .tool: ToolWording.step(name) ?? name
        }
    }

    /// What Jarvis does without asking again.
    public var detail: String {
        switch kind {
        case .app: "Works in this app"
        case .site: "Opens links to this site"
        case .tool: "Does this without the screen"
        }
    }

    /// What stands above the list.
    public static let note = "Jarvis asked you once about these, and you said yes. It still asks before the risky steps in them."
}

extension JarvisCoordinator {
    /// Takes an approval back: Jarvis asks again before the next use. Throws when the memory cannot
    /// be read or written.
    public func askAgain(about allowed: OnceAllowed) async throws {
        func names(_ kind: OnceAllowed.Kind) -> [String] { allowed.kind == kind ? [allowed.name] : [] }
        let approvals = StandingApprovals(apps: names(.app), sites: names(.site), tools: names(.tool))
        let change: MemoryChanges.Change = { try memoryWithoutApprovals(memoryJson: $0, approvals: approvals) }
        try await changeMemory { _ in change }
    }
}
