import Foundation

/// A group of tools the owner switches on or off as one, with one iOS permission.
public enum ConnectionGroup: String, Codable, Sendable, CaseIterable, Identifiable {
    case calendar, reminders, contacts, alarms, music, location, device, shortcuts

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .calendar: "Calendar"
        case .reminders: "Reminders"
        case .contacts: "Contacts"
        case .alarms: "Alarms and timers"
        case .music: "Music"
        case .location: "Location"
        case .device: "Battery and storage"
        case .shortcuts: "Shortcuts"
        }
    }

    /// The app whose data it reaches; `nil` for what belongs to none.
    public var app: String? { NativeToolSpecs.specs(of: self).first?.app }

    /// What Jarvis can do with it, one line each.
    public var abilities: [String] {
        switch self {
        case .calendar: ["See your events", "Add an event", "Delete one event, after asking you"]
        case .reminders: ["See your open reminders", "Add a reminder", "Mark one as done"]
        case .contacts: ["Look up a phone number or a mail address by name"]
        case .alarms: ["Set an alarm or start a timer", "List and cancel the ones it set, not those of the Clock app"]
        case .music: ["Play a song, album, artist or playlist of your library", "Play, pause and skip"]
        case .location: ["Say where you are"]
        case .device: ["Read the battery level, free storage and Low Power Mode"]
        case .shortcuts: ["Run the Shortcuts you list below, and no others"]
        }
    }

    /// What the owner should know before switching it on, `nil` when there is nothing.
    public var note: String? {
        switch self {
        case .calendar, .reminders, .contacts, .music, .device: nil
        case .alarms: "They ring in silent mode and in a Focus, as those of Clock do. When one rings, the lock screen says what it is for. While a timer counts down there, its name is not shown."
        case .location: "To name the place, iOS sends its position to Apple. Nothing else leaves the phone."
        case .shortcuts: "A Shortcut can do anything you built into it. Jarvis comes back to the front when it ends."
        }
    }
}

/// The owner's connections: which groups are on (none at first) and which Shortcuts Jarvis
/// may run.
public struct ConnectionSettings: Codable, Sendable, Equatable {
    public private(set) var on: Set<ConnectionGroup>
    /// "Shortcuts Jarvis may run", in the owner's order.
    public private(set) var shortcuts: [ListedShortcut]

    public init(on: Set<ConnectionGroup> = [], shortcuts: [ListedShortcut] = []) {
        self.on = on
        self.shortcuts = shortcuts
    }

    public func isOn(_ group: ConnectionGroup) -> Bool { on.contains(group) }

    public mutating func set(_ group: ConnectionGroup, on isOn: Bool) {
        if isOn { on.insert(group) } else { on.remove(group) }
    }

    /// Adds a Shortcut, or replaces the one with the same `id`.
    public mutating func save(_ shortcut: ListedShortcut) throws(ListedShortcut.Problem) {
        var shortcut = shortcut
        shortcut.name = shortcut.name.trimmingCharacters(in: .whitespacesAndNewlines)
        shortcut.purpose = shortcut.purpose.trimmingCharacters(in: .whitespacesAndNewlines)
        if let problem = shortcut.problem { throw problem }
        // Two names that read the same to the model could not be told apart in a call either.
        guard !shortcuts.contains(where: { $0.id != shortcut.id && PlainText.key($0.name) == PlainText.key(shortcut.name) }) else { throw .listedAlready }
        if let at = shortcuts.firstIndex(where: { $0.id == shortcut.id }) {
            shortcuts[at] = shortcut
        } else {
            guard shortcuts.count < Self.maxShortcuts else { throw .tooMany }
            shortcuts.append(shortcut)
        }
    }

    /// Why `shortcut` could not be saved as it is; `nil` when it could.
    public func problem(with shortcut: ListedShortcut) -> ListedShortcut.Problem? {
        var tried = self
        do throws(ListedShortcut.Problem) { try tried.save(shortcut) } catch { return error }
        return nil
    }

    /// Whether `shortcut` is listed as it is: saving it again would change nothing.
    public func lists(_ shortcut: ListedShortcut) -> Bool {
        var tried = self
        return (try? tried.save(shortcut)) != nil && tried == self
    }

    public mutating func removeShortcut(id: UUID) {
        shortcuts.removeAll { $0.id == id }
    }

    /// More would never be read by a model whose prompt lists eight tools.
    public static let maxShortcuts = 50

    enum CodingKeys: String, CodingKey {
        case on, shortcuts
    }

    /// Reads what it can and leaves out the rest, which switches less on, never more: a
    /// group this version does not know stays off, a Shortcut that cannot be used is not run.
    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let names = (try? c.decodeIfPresent([String].self, forKey: .on)) ?? []
        on = Set(names.compactMap(ConnectionGroup.init))
        var kept = ConnectionSettings()
        for entry in (try? c.decodeIfPresent([Lenient<ListedShortcut>].self, forKey: .shortcuts)) ?? [] {
            if let shortcut = entry.value { try? kept.save(shortcut) }
        }
        shortcuts = kept.shortcuts
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(ConnectionGroup.allCases.filter(on.contains).map(\.rawValue), forKey: .on)
        try c.encode(shortcuts, forKey: .shortcuts)
    }
}

/// An element that may not decode, so one bad entry does not lose the others.
private struct Lenient<Value: Decodable>: Decodable {
    let value: Value?

    init(from decoder: any Decoder) throws {
        value = try? Value(from: decoder)
    }
}

/// One Shortcut the owner lets Jarvis run.
public struct ListedShortcut: Codable, Sendable, Equatable, Identifiable {
    public var id: UUID
    /// Exactly as in the Shortcuts app.
    public var name: String
    /// What it does, in the owner's words: the model reads this to choose it.
    public var purpose: String
    /// It takes text to work with.
    public var takesText: Bool
    /// Ask before every run, whatever else is allowed. On unless the owner turned it off.
    public var asksEveryTime: Bool

    public init(id: UUID = UUID(), name: String, purpose: String = "", takesText: Bool = false, asksEveryTime: Bool = true) {
        self.id = id
        self.name = name
        self.purpose = purpose
        self.takesText = takesText
        self.asksEveryTime = asksEveryTime
    }

    enum CodingKeys: String, CodingKey {
        case id, name, purpose
        case takesText = "takes_text"
        case asksEveryTime = "asks_every_time"
    }

    /// A missing or unusable "ask every time" reads as on.
    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = (try? c.decodeIfPresent(UUID.self, forKey: .id)) ?? UUID()
        name = try c.decode(String.self, forKey: .name)
        purpose = (try? c.decodeIfPresent(String.self, forKey: .purpose)) ?? ""
        takesText = (try? c.decodeIfPresent(Bool.self, forKey: .takesText)) ?? false
        asksEveryTime = (try? c.decodeIfPresent(Bool.self, forKey: .asksEveryTime)) ?? true
    }

    /// Why an entry cannot be listed.
    public enum Problem: Error, Sendable, Equatable, CustomStringConvertible {
        case noName
        case nameTooLong
        case nameUnusable
        case purposeTooLong
        case listedAlready
        case tooMany

        public var description: String {
            switch self {
            case .noName: "Give the Shortcut's name."
            case .nameTooLong: "The name is longer than \(ListedShortcut.maxName) characters."
            case .nameUnusable: "The name has a line break or an invisible character in it. Type it as Shortcuts shows it."
            case .purposeTooLong: "Say what it does in at most \(ListedShortcut.maxPurpose) characters."
            case .listedAlready: "A Shortcut of this name is already listed."
            case .tooMany: "At most \(ConnectionSettings.maxShortcuts) Shortcuts can be listed."
            }
        }
    }

    /// The core shows a tool's name up to this length (in scalars) in its questions; longer
    /// names could not be told apart there.
    public static let maxName = 60
    /// One line of a prompt.
    public static let maxPurpose = 140

    public var problem: Problem? {
        if name.isEmpty { return .noName }
        if name.unicodeScalars.count > Self.maxName { return .nameTooLong }
        // What the question shows must be what runs: a name with characters that are not drawn
        // is not listed.
        if name.unicodeScalars.contains(where: Self.isNotDrawn) { return .nameUnusable }
        if purpose.unicodeScalars.count > Self.maxPurpose { return .purposeTooLong }
        return nil
    }

    private static func isNotDrawn(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar.properties.generalCategory {
        case .control, .lineSeparator, .paragraphSeparator, .surrogate, .privateUse, .unassigned: true
        case .spaceSeparator: scalar != " "
        // Emoji and several scripts are written with joiners.
        case .format: scalar != "\u{200D}" && scalar != "\u{200C}"
        default: false
        }
    }
}
