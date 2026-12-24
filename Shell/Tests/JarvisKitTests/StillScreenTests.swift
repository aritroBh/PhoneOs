import Foundation
import Synchronization
import Testing
@testable import JarvisKit

// When the runner may look after a command (`StillScreen`), and which differences between two
// pictures count (`ScreenThumbnail`). Time passes only when the code under test sleeps or a
// picture is taken.

/// A screen that shows one picture after the other: from `at` milliseconds on, `picture`.
private final class Film: Sendable {
    private let scenes: [(at: UInt64, picture: ScreenThumbnail?)]
    /// What taking one picture costs.
    private let costMs: UInt64
    let now = Mutex<UInt64>(0)
    let taken = Mutex(0)

    init(costMs: UInt64 = 40, _ scenes: [(at: UInt64, picture: ScreenThumbnail?)]) {
        self.scenes = scenes
        self.costMs = costMs
    }

    func wait(_ still: StillScreen = StillScreen()) async throws -> StillScreen.Outcome {
        try await still.wait(
            picture: { [self] in
                let at = now.withLock { $0 }
                now.withLock { $0 += costMs }
                taken.withLock { $0 += 1 }
                return scenes.last { $0.at <= at }?.picture
            },
            sleep: { [self] pause in now.withLock { $0 += pause.wholeMilliseconds } },
            clock: { [self] in now.withLock { $0 } }
        )
    }
}

private func plain(_ brightness: UInt8, _ change: (inout [UInt8]) -> Void = { _ in }) -> ScreenThumbnail {
    var fields = [UInt8](repeating: brightness, count: ScreenThumbnail.columns * ScreenThumbnail.rows)
    change(&fields)
    return ScreenThumbnail(fields: fields)!
}

@Suite("When the screen stands still")
struct StillScreenTests {
    private let one = plain(30)
    private let two = plain(200)

    @Test("a screen that does not move: over after the quiet time, not before")
    func still() async throws {
        let film = Film([(0, one)])
        #expect(try await film.wait() == .still)
        let took = film.now.withLock { $0 }
        #expect(took >= 600 && took < 900, "\(took) ms")
    }

    @Test("a page that slides in: the quiet time counts from its last movement")
    func moves() async throws {
        let film = Film([(0, one), (300, plain(90)), (500, two)])
        #expect(try await film.wait() == .still)
        let took = film.now.withLock { $0 }
        #expect(took >= 500 + 600 && took < 1_500, "\(took) ms")
    }

    @Test("a film that never stops: the look is made after two seconds all the same")
    func never() async throws {
        let film = Film((0..<100).map { (UInt64($0) * 100, plain(UInt8($0 * 37 % 251))) })
        #expect(try await film.wait() == .moving)
        let took = film.now.withLock { $0 }
        #expect(took >= 2_000 && took < 2_300, "\(took) ms")
    }

    @Test("a phone that takes long for a picture is not asked for more of them than fit")
    func slowPictures() async throws {
        let film = Film(costMs: 900, [(0, one)])
        #expect(try await film.wait() == .still)
        #expect(film.taken.withLock { $0 } == 2)
    }

    @Test("without pictures the runner waits as long as it did before")
    func noPictures() async throws {
        let film = Film([(0, nil)])
        #expect(try await film.wait() == .notSeen)
        #expect(film.now.withLock { $0 } >= 700)
        #expect(film.taken.withLock { $0 } == 1)
    }

    @Test("a runner that is no longer waited for stops watching")
    func cancelled() async {
        let task = Task {
            try await StillScreen().wait(picture: { plain(UInt8.random(in: 0...255)) }, sleep: { try await Task.sleep(for: $0) },
                                         clock: { 0 })
        }
        task.cancel()
        await #expect(throws: CancellationError.self) { try await task.value }
    }

    // MARK: - What counts as a change

    @Test("a blinking cursor and a minute that passes are no movement; a row that appears is")
    func changes() {
        // A cursor is two points wide: it changes one or two fields.
        #expect(!plain(30).differs(from: plain(30) { $0[700] = 120; $0[732] = 120 }))
        // Every field a little: the screen dims.
        #expect(!plain(30).differs(from: plain(36)))
        let row = plain(30) { fields in
            for column in 0..<ScreenThumbnail.columns { fields[10 * ScreenThumbnail.columns + column] = 60 }
        }
        #expect(plain(30).differs(from: row))
        #expect(!row.differs(from: row))
    }

    @Test("a thumbnail has exactly its fields")
    func size() {
        #expect(ScreenThumbnail(fields: []) == nil)
        #expect(ScreenThumbnail(fields: [UInt8](repeating: 0, count: ScreenThumbnail.columns * ScreenThumbnail.rows + 1)) == nil)
    }
}
