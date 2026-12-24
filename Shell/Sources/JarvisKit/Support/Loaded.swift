import Dispatch
import Foundation
import Synchronization

/// A value made on another thread from the moment this exists, so that making it (reading and
/// parsing a file) does not hold up whoever needs it later. For the launch: the stores are read
/// while the first screen is put together.
public final class Loaded<Value: Sendable>: Sendable {
    private let made = Mutex<Value?>(nil)
    private let ready = DispatchSemaphore(value: 0)

    /// Starts `make` at once. The main thread may have to wait for it, so it runs at the
    /// main thread's priority.
    public init(_ make: @escaping @Sendable () -> Value) {
        DispatchQueue.global(qos: .userInteractive).async { [self] in
            let value = make()
            made.withLock { $0 = value }
            ready.signal()
        }
    }

    /// The value; waits when it is not there yet.
    public var value: Value {
        if let value = made.withLock({ $0 }) { return value }
        ready.wait()
        // For the next one that waits.
        ready.signal()
        return made.withLock { $0! }
    }
}
