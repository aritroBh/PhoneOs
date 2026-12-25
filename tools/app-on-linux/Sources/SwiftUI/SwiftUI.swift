// Stands in for what the app model uses of SwiftUI (and of Combine through it).
@_exported import Foundation
@_exported import Observation

public enum ScenePhase { case active, inactive, background }

/// Counts how often a model told every view that something changed. The app model never does:
/// it is `@Observable`.
public final class ObservableObjectPublisher: @unchecked Sendable {
    nonisolated(unsafe) public static var sends = 0
    nonisolated(unsafe) public static var onSend: (() -> Void)?
    public init() {}
    public func send() {
        Self.sends += 1
        Self.onSend?()
    }
}

public protocol ObservableObject: AnyObject {
    var objectWillChange: ObservableObjectPublisher { get }
}

nonisolated(unsafe) private var publishers: [ObjectIdentifier: ObservableObjectPublisher] = [:]

extension ObservableObject {
    public var objectWillChange: ObservableObjectPublisher {
        if let known = publishers[ObjectIdentifier(self)] { return known }
        let new = ObservableObjectPublisher()
        publishers[ObjectIdentifier(self)] = new
        return new
    }
}
