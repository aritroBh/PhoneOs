import Foundation

/// Where the model library keeps its files, below one folder in Application Support:
///
/// - `models.json`: what is installed (with each file's size, date and SHA-256) and what is
///   being downloaded.
/// - `<id>.gguf`: an installed model. A file has this name only after it was checked.
/// - `incoming/<id>-<run>/`: one download that has not been checked: its pieces and the
///   whole file being put together from them.
public struct ModelFiles: Sendable, Equatable {
    public let directory: URL

    public init(directory: URL) {
        self.directory = directory
    }

    var index: URL { directory.appendingPathComponent("models.json") }
    var incoming: URL { directory.appendingPathComponent("incoming", isDirectory: true) }

    func model(_ id: String) -> URL { directory.appendingPathComponent("\(id).gguf") }

    func run(_ model: String, _ run: String) -> URL {
        incoming.appendingPathComponent("\(model)-\(run)", isDirectory: true)
    }

    /// Where a finished piece goes.
    public func piece(_ id: ModelPieceID) -> URL {
        run(id.model, id.run).appendingPathComponent("\(id.index).piece")
    }

    /// The whole file, before it is checked.
    func whole(_ model: String, _ run: String) -> URL {
        self.run(model, run).appendingPathComponent("whole.part")
    }

    /// Whether `text` can be part of a file name here: 1 to 64 small letters, digits, `.`,
    /// `-` and `_`, not starting with a dot.
    static func isPlainName(_ text: some StringProtocol) -> Bool {
        !text.isEmpty && text.utf8.count <= 64 && text.first != "." && text.utf8.allSatisfy {
            (UInt8(ascii: "a")...UInt8(ascii: "z")).contains($0) || (UInt8(ascii: "0")...UInt8(ascii: "9")).contains($0)
                || $0 == UInt8(ascii: ".") || $0 == UInt8(ascii: "-") || $0 == UInt8(ascii: "_")
        }
    }

    /// Makes a folder of the library, out of the backup and readable after the first unlock.
    func makeFolder(_ url: URL) throws {
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        ModelFile.setAttributes(url)
    }

    /// Takes in the file a finished system download left at `location` as piece `id`. The
    /// system deletes its file as soon as its report returns, so this is done on the spot.
    public func takeIn(_ location: URL, as id: ModelPieceID) throws {
        try makeFolder(run(id.model, id.run))
        try ModelFile.move(location, over: piece(id))
        ModelFile.setAttributes(piece(id))
    }

    /// Whether what `request` asks for has arrived, complete.
    func holds(_ request: ModelPieceRequest) -> Bool {
        ModelFile.size(piece(request.id)) == Int64(request.range.count)
    }

    /// Deletes every folder in `incoming` that is not one of `runs`.
    func removeStrays(keeping runs: Set<String>) {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: incoming.path)) ?? []
        for name in names where !runs.contains(name) {
            try? FileManager.default.removeItem(at: incoming.appendingPathComponent(name))
        }
    }
}

/// How a model file is cut into pieces for the download.
///
/// Why pieces, and not the system's own way to continue a download (its "resume data"): the
/// address in the catalog sends the phone on to a storage server with an address that works
/// for one hour (measured: `Expires` was 3,599 s ahead), and the resume data is bound to what
/// was being fetched, so a download of gigabytes that was paused for longer, or is slower,
/// would begin again from nothing. Every piece is asked for at the catalog's address; a
/// finished piece stays, whatever happens to the others.
struct ModelPiecePlan: Sendable, Equatable {
    /// 64 MiB: under two minutes at 5 Mbit/s, so three at a time are well inside the hour, and
    /// little to fetch again after a pause; a model is then about 40 pieces, few enough to hand
    /// to the system all at once, which it needs to go on while Jarvis is suspended.
    static let pieceBytes: Int64 = 64 << 20

    let bytes: Int64
    let pieceBytes: Int64

    init(bytes: Int64, pieceBytes: Int64 = ModelPiecePlan.pieceBytes) {
        self.bytes = max(bytes, 1)
        self.pieceBytes = max(pieceBytes, 1)
    }

    var count: Int { Int((bytes + pieceBytes - 1) / pieceBytes) }
    /// One piece: the file is asked for as a whole.
    var isWholeFile: Bool { count == 1 }

    func range(_ index: Int) -> Range<Int64> {
        let start = Int64(index) * pieceBytes
        return start..<min(start + pieceBytes, bytes)
    }
}

/// The files of one download on disk. What has arrived is read from the disk every time:
/// that is the truth after a restart, whatever was or was not reported.
struct ModelStaging: Sendable {
    let files: ModelFiles
    let model: String
    let run: String
    let plan: ModelPiecePlan

    var directory: URL { files.run(model, run) }
    var whole: URL { files.whole(model, run) }

    func id(_ index: Int) -> ModelPieceID { ModelPieceID(model: model, run: run, index: index) }

    /// Bytes at the start of the file that are already put together.
    private var joined: Int64 { ModelFile.size(whole) ?? 0 }

    /// Whether piece `index` is on disk, complete.
    func has(_ index: Int) -> Bool {
        let range = plan.range(index)
        return joined >= range.upperBound || ModelFile.size(files.piece(id(index))) == Int64(range.count)
    }

    var missing: [Int] { (0..<plan.count).filter { !has($0) } }

    /// Bytes of the complete pieces.
    var arrivedBytes: Int64 {
        (0..<plan.count).filter { has($0) }.reduce(0) { $0 + Int64(plan.range($1).count) }
    }

    /// Joins the pieces into the whole file, deleting each once it is in (so this needs room
    /// for one piece, not for a second copy). It can be cut short at any moment and called
    /// again: the file is first cut back to whole pieces. Blocks.
    func join(stop: StopFlag) throws {
        let have = joined
        let done = (0..<plan.count).filter { plan.range($0).upperBound <= have }.count
        let start = done == 0 ? 0 : plan.range(done - 1).upperBound
        if have > start { try ModelFile.cut(whole, to: start) }
        for index in done..<plan.count {
            let piece = files.piece(id(index))
            try ModelFile.append(piece, to: whole, stop: stop)
            try? FileManager.default.removeItem(at: piece)
        }
    }

    func remove() {
        try? FileManager.default.removeItem(at: directory)
    }
}
