import Foundation

/// `contacts_find` over `ContactsPort`.
struct ContactTools {
    let port: any ContactsPort
    /// Whether iOS lets Jarvis see only contacts the owner chose.
    let onlyChosen: @Sendable () async -> Bool

    /// People listed, and numbers or addresses of each.
    static let maxPeople = 5
    static let maxWays = 4

    func find(_ arguments: NativeArguments) async throws -> String {
        let name = try arguments.required("name")
        let found = try await port.find(name: name).sorted { ($0.name, $0.organization ?? "") < ($1.name, $1.organization ?? "") }
        // The whole name is the person that is meant. Else a whole word of it comes before a
        // part of one: "Sam" is Sam before Samantha.
        let given = PlainText.key(name)
        let same = found.filter { PlainText.key($0.name) == given }
        let word = found.filter { PlainText.key($0.name).split(separator: " ").contains { $0 == given } }
        let ordered = same.isEmpty ? word + found.filter { !word.contains($0) } : same
        guard !ordered.isEmpty else {
            let limit = await onlyChosen() ? " Jarvis sees only the contacts chosen for it in iOS." : ""
            throw ToolError.failed("Nobody in the contacts is called “\(PlainText.line(name, max: 60))”.\(limit)")
        }
        let shown = ordered.prefix(Self.maxPeople).map(entry)
        let (text, listed) = ResultList.fitting(Array(shown))
        guard ordered.count > 1 else { return "\(text)." }
        let cut = listed < ordered.count ? ", the first \(listed)" : ""
        return "\(ordered.count) people\(cut): \(text)."
    }

    /// `Alex Rivera (Acme): mobile +1 555 0142, mail alex@example.com`
    private func entry(_ card: ContactCard) -> String {
        var name = PlainText.line(card.name, max: 60)
        let organization = PlainText.line(card.organization ?? "", max: 40)
        if name.isEmpty {
            name = organization.isEmpty ? "(no name)" : organization
        } else if !organization.isEmpty {
            name += " (\(organization))"
        }
        let phones = card.phones.prefix(Self.maxWays).map { way($0, or: "phone") }
        let mails = card.mails.prefix(Self.maxWays).map { "mail " + PlainText.line($0.value, max: 80) }
        let ways = phones + mails
        let more = card.phones.count + card.mails.count - ways.count
        guard !ways.isEmpty else { return "\(name): no number and no mail address" }
        return "\(name): \(ways.joined(separator: ", "))\(more > 0 ? ", \(more) more not listed" : "")"
    }

    private func way(_ way: ContactCard.Way, or fallback: String) -> String {
        let label = PlainText.line(way.label, max: 20)
        return "\(label.isEmpty ? fallback : label) \(PlainText.line(way.value, max: 40))"
    }
}
