import Foundation

/// The one way the owner's settings change on Jarvis's screens. A change that loosens something
/// (`SettingsChange.loosened`) counts once iOS has made sure that it is the owner who made it;
/// until then, and when it was not, everything stays as it was. Any other change counts at once
/// and asks nobody.
@MainActor
public final class SettingsChanges {
    private struct Wish {
        let old: JarvisSettings
        let new: JarvisSettings
        let about: Set<String>
    }

    private let owner: OwnerCheck
    private let current: @MainActor () -> JarvisSettings
    private let take: @MainActor (JarvisSettings) -> Void
    private let refused: @MainActor (String?) -> Void
    private var waiting: [Wish] = []
    private var asking = false

    /// `current` and `take`: the settings that count. `refused`: why the last change came to
    /// nothing, `nil` when there is nothing (more) to say.
    public init(owner: OwnerCheck, current: @escaping @MainActor () -> JarvisSettings,
                take: @escaping @MainActor (JarvisSettings) -> Void, refused: @escaping @MainActor (String?) -> Void) {
        self.owner = owner
        self.current = current
        self.take = take
        self.refused = refused
    }

    /// The owner wants `new` instead of the settings that count.
    public func change(to new: JarvisSettings) {
        let old = current()
        let about = SettingsChange.loosened(from: old, to: new)
        guard !owner.isFree(about) else {
            refused(nil)
            return take(new)
        }
        waiting.append(Wish(old: old, new: new, about: about))
        guard !asking else { return }
        asking = true
        Task {
            refused(nil)
            // One touch can make several changes; they wait for one answer.
            while !waiting.isEmpty {
                let wishes = waiting
                waiting = []
                let isOwner = await owner.passes(.settings, about: wishes.reduce(into: []) { $0.formUnion($1.about) })
                for wish in wishes {
                    if isOwner, let changed = current().with(changeFrom: wish.old, to: wish.new) { take(changed) } else { refused(OwnerCheck.refusedText) }
                }
            }
            asking = false
        }
    }
}

extension JarvisSettings {
    /// These settings with what differs between `old` and `new` as `new` has it. While iOS asked,
    /// something else may have changed.
    func with(changeFrom old: JarvisSettings, to new: JarvisSettings) -> JarvisSettings? {
        guard self != old else { return new }
        let encoder = JSONEncoder(), decoder = JSONDecoder()
        guard let json = try? [self, old, new].map({ try JSONValue(parsing: encoder.encode($0)) }),
              let changed = try? json[0].with(changeFrom: json[1], to: json[2]).encoded() else { return nil }
        return try? decoder.decode(JarvisSettings.self, from: changed)
    }
}

extension JSONValue {
    /// The same for a value: an object member by member, a list entry by entry.
    func with(changeFrom old: JSONValue?, to new: JSONValue) -> JSONValue {
        switch (self, old, new) {
        case (.object(var mine), .object(let old), .object(let new)):
            for key in Set(old.keys).union(new.keys) where old[key] != new[key] {
                mine[key] = new[key].map { (mine[key] ?? .null).with(changeFrom: old[key], to: $0) }
            }
            return .object(mine)
        case (.array(let mine), .array(let old), .array(let new)):
            return .array(mine.filter { new.contains($0) || !old.contains($0) } + new.filter { !old.contains($0) && !mine.contains($0) })
        default:
            return new
        }
    }
}
