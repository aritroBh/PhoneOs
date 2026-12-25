import Foundation

/// `music_play` and `music_control` over `MusicPort`.
struct MusicTools {
    let port: any MusicPort

    func play(_ arguments: NativeArguments) async throws -> String {
        let name = try arguments.required("name")
        let kind = try arguments.choice("kind", MusicKind.self)
        let shuffled = try arguments.flag("shuffle")
        let found = distinct(try await search(name, kind.map { [$0] } ?? MusicKind.allCases))
        let exact = found.filter { isExactly(name, $0) }
        // One that is called exactly so is meant, whatever else has the words in its name.
        let meant = exact.isEmpty ? found : exact
        let what = "\(kind.map { "\($0.rawValue) " } ?? "")“\(PlainText.line(name, max: 60))”"
        guard let item = meant.first else {
            throw ToolError.failed("Nothing in the music library is called \(what). Only the owner's library can be played, not the whole Apple Music catalogue.")
        }
        guard meant.count == 1 else {
            // Names that begin alike look the same when they are cut.
            let alike = Set(meant.map { entry($0) }).count < meant.count
            let list = ResultList.fitting(meant.map { entry($0, nameUpTo: alike ? 160 : 60) })
            let cut = list.count < meant.count ? ", the first \(list.count)" : ""
            throw ToolError.failed("Nothing was played: \(meant.count) match \(what)\(cut): \(list.text). Give the whole name with the artist, or kind.")
        }
        try Task.checkCancellation()
        try await port.play(item, shuffled: shuffled)
        return "Playing in Music: \(entry(item))\(shuffled ? ", shuffled" : "")."
    }

    func control(_ arguments: NativeArguments) async throws -> String {
        guard let action = try arguments.choice("action", MusicAction.self) else { throw ToolError.invalidArguments("action is missing") }
        guard let before = try await port.nowPlaying() else {
            throw ToolError.failed("Nothing is queued in the Music app. Name something to play with music_play.")
        }
        // What is heard then is another app's, and iOS lets Jarvis control only Music.
        guard before.playing || action == .play else {
            throw ToolError.failed("Nothing was changed: the Music app is not playing. If another app plays, do it there.")
        }
        try Task.checkCancellation()
        try await port.control(action)
        let now = try await port.nowPlaying() ?? before
        let song = now.title.map { ": “\(PlainText.line($0, max: 60))”\(by(now.artist))" } ?? ""
        return switch action {
        case .pause: "Paused\(song)."
        case .play: "Playing\(song)."
        case .next, .previous: "Skipped to the \(action.rawValue) one\(song)\(now.playing ? "" : ", paused")."
        }
    }

    /// Whatever has every word of `name` in its own name or its artist's.
    private func search(_ name: String, _ kinds: [MusicKind]) async throws -> [MusicItem] {
        let text = PlainText.line(name, max: 200)
        // "So What by Miles Davis": "by" is in neither, and the word at which a result cut a long
        // name ("Pr…") is no whole one.
        let named = text.split(separator: " ").map(String.init).filter { PlainText.key($0) != "by" && !$0.hasSuffix("…") }
        let words = named.isEmpty ? [text] : named
        // The library looks for one text at a time: the longest word leaves the least to read.
        // Apple does not say whether its search minds case and accents, so when nothing is
        // found that way everything is read.
        for word in [words.max { $0.count < $1.count }, nil] {
            var found: [MusicItem] = []
            for kind in kinds {
                found += try await port.items(kind, containing: word)
                    .filter { PlainText.matches(words.joined(separator: " "), [$0.name, $0.artist]) }
            }
            if !found.isEmpty { return found }
        }
        return []
    }

    /// The same song on two albums, or an album stored twice, is one thing to choose.
    private func distinct(_ items: [MusicItem]) -> [MusicItem] {
        var seen: Set<[String]> = []
        return items.filter { seen.insert([$0.kind.rawValue, PlainText.key($0.name), PlainText.key($0.artist ?? "")]).inserted }
    }

    /// Whether `given` is the item's name, alone or with its artist ("So What by Miles Davis"),
    /// also as a result shows a long one ("Symphony No. 9 in D Mi… by Berliner Philharmoniker").
    private func isExactly(_ given: String, _ item: MusicItem) -> Bool {
        let (given, name) = (PlainText.key(given), PlainText.key(item.name))
        if let cut = given.firstIndex(of: "…"), cut > given.startIndex, name != given {
            let rest = given[given.index(after: cut)...].trimmingCharacters(in: .whitespaces)
            let artist = rest.hasPrefix("by ") ? String(rest.dropFirst(3)) : rest
            return PlainText.names(String(given[...cut]), item.name) && (artist.isEmpty || PlainText.names(artist, item.artist ?? ""))
        }
        guard let artist = item.artist.map(PlainText.key), !artist.isEmpty else { return given == name }
        return [name, "\(name) \(artist)", "\(name) by \(artist)", "\(artist) \(name)"].contains(given)
    }

    /// `the album “Kind of Blue” by Miles Davis`
    private func entry(_ item: MusicItem, nameUpTo length: Int = 60) -> String {
        "the \(item.kind.rawValue) “\(PlainText.line(item.name, max: length))”\(by(item.artist))"
    }

    private func by(_ artist: String?) -> String {
        let artist = PlainText.line(artist ?? "", max: 40)
        return artist.isEmpty ? "" : " by \(artist)"
    }
}
