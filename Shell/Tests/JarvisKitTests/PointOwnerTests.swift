import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

// What lies at the point of a touch, and what follows from it (`PointOwner`).

@Suite("Whose element lies under the finger")
struct PointOwnerTests {
    private let app = "com.example.mail"
    private let screen = Size(width: 440, height: 956)

    @Test("the app, SpringBoard, another active app, or a part that iOS shows inside the app")
    func kinds() {
        func owner(_ hit: Int32?, app: Int32? = 10) -> PointOwner {
            PointOwner(hit: hit, app: app, springBoard: 1, active: { [1, 10, 20] })
        }
        #expect(owner(10) == .expected)
        #expect(owner(1) == .springBoard)
        #expect(owner(20) == .another)
        #expect(owner(77) == .part)
        #expect(owner(nil) == .unknown)
        #expect(owner(20, app: nil) == .unknown)
    }

    @Test("which apps are active is asked only when it matters: it costs time before every touch")
    func lazily() {
        for hit in [10, 1, nil] as [Int32?] {
            _ = PointOwner(hit: hit, app: 10, springBoard: 1, active: {
                Issue.record("asked for \(String(describing: hit))")
                return []
            })
        }
    }

    @Test("the Home Screen where the app should be: the touch is not sent, and Jarvis looks again")
    func homeScreen() {
        let refusal = PointOwner.springBoard.refusal(for: app, y: 400, screen: screen)
        #expect(refusal?.ok == false)
        #expect(refusal?.failure == .stale)
        #expect(refusal?.error?.contains(app) == true)
        #expect(PointOwner.another.refusal(for: app, y: 400, screen: screen)?.failure == .stale)
    }

    @Test("a keyboard, a web page, a picker, or no answer: the touch goes out", arguments: [
        PointOwner.expected, .part, .unknown,
    ])
    func goes(_ owner: PointOwner) {
        #expect(owner.refusal(for: app, y: 400, screen: screen) == nil)
    }

    @Test("the status bar and the line at the bottom are SpringBoard's over every app")
    func edges() {
        #expect(PointOwner.springBoard.refusal(for: app, y: 50, screen: screen) == nil)
        #expect(PointOwner.springBoard.refusal(for: app, y: 940, screen: screen) == nil)
        #expect(PointOwner.springBoard.refusal(for: app, y: 64, screen: screen) != nil)
        #expect(PointOwner.springBoard.refusal(for: app, y: 922, screen: screen) != nil)
        // Another app is never there by right.
        #expect(PointOwner.another.refusal(for: app, y: 50, screen: screen) != nil)
    }

    @Test("where SpringBoard is expected it is no surprise; another app is", arguments: [
        TopLayer.springBoard, TopLayer.spotlight, FrontApp.unidentified,
    ])
    func systemLayers(_ top: String) {
        #expect(PointOwner.springBoard.refusal(for: top, y: 400, screen: screen) == nil)
        #expect(PointOwner.another.refusal(for: top, y: 400, screen: screen)?.failure == .stale)
    }

    @Test("an app is on the screen when one of three points is its own")
    func onScreen() {
        func isOn(_ owners: [PointOwner]) -> (on: Bool, asked: Int) {
            var left = owners
            var points: [Double] = []
            let on = PointOwner.isOnScreen(screen) { x, y in
                #expect(x == 220)
                points.append(y)
                return left.removeFirst()
            }
            #expect(points == [478, 239, 717].prefix(points.count).map { $0 })
            return (on, points.count)
        }
        #expect(isOn([.expected]) == (true, 1))
        // An alert, or a sheet of another process, in the middle.
        #expect(isOn([.springBoard, .expected]) == (true, 2))
        #expect(isOn([.part, .springBoard, .expected]) == (true, 3))
        // The Home Screen; the app's state still says "foreground".
        #expect(isOn([.springBoard, .springBoard, .springBoard]) == (false, 3))
        #expect(isOn([.part, .another, .unknown]) == (false, 3))
        // Nothing speaks against it.
        #expect(isOn([.part, .part, .part]) == (true, 3))
        #expect(isOn([.unknown, .unknown, .unknown]) == (true, 3))
    }
}
