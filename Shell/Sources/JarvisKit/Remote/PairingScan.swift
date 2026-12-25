import Foundation
import JarvisCore

/// Where the camera stands that reads the pairing code off the other phone, and what the owner is
/// told about it. Wherever it cannot look, typing the code still can.
public enum PairingCameraState: String, Sendable, Equatable, CaseIterable {
    /// iOS is asking the owner.
    case asking
    case looking
    /// A task runs on this phone and has it to itself: iOS is reported to refuse the text runner's
    /// touches while an app has the camera open (docs/research/iphone/runner-alone.md).
    case paused
    /// Another app has the camera, or the phone is too hot for it. It comes back by itself.
    case interrupted
    /// It broke off and does not come back by itself.
    case stopped
    /// The owner said no, or took it away in Settings.
    case denied
    /// Forbidden by Screen Time or a profile: the owner cannot allow it here.
    case restricted
    /// This device has none, or it does not open (every simulator).
    case missing

    public var text: String {
        switch self {
        case .asking: "This iPhone asks you whether Jarvis may use the camera."
        case .looking: "Point the camera at the code on the other phone, until it fills about half of the picture."
        case .paused: "Jarvis works on this iPhone now. The camera comes back when it is done."
        case .interrupted: "The camera cannot be used now, because another app has it or the iPhone is too warm. Wait a moment, or type the code."
        case .stopped: "The camera stopped. Close this and tap Scan again, or type the code."
        case .denied: "iOS does not let Jarvis use the camera. Switch it on in Settings > Privacy & Security > Camera; Jarvis then starts anew. Or type the code."
        case .restricted: "The camera is not allowed on this iPhone, by Screen Time or a profile. Type the code."
        case .missing: "Jarvis finds no camera on this device. Type the code."
        }
    }

    /// Only the owner can change it, in the phone's Settings.
    public var opensSettings: Bool { self == .denied }

    /// Whether the camera may be open: only while the owner looks at the page (`inFront` is false
    /// already in the app switcher and on the lock screen), not while a task runs on this phone, and
    /// not under a question of Jarvis's: the page closes with the code, the question with the page,
    /// and that counts as a No.
    public static func mayLook(inFront: Bool, taskRuns: Bool, asks: Bool) -> Bool { inFront && !taskRuns && !asks }

    /// How far the camera zooms in, so that a code which fills much of the picture is also far enough
    /// away to be sharp: the main camera of a newer Pro iPhone sees nothing sharp nearer than 20 cm,
    /// and people hold a small code as near as it fills the picture. `nearest`: the distance from
    /// which it is, in millimetres (unknown: -1). `view`: how wide it sees, in degrees.
    public static func zoom(nearest: Int, view: Double) -> Double {
        guard nearest > 0, view > 0, view < 180 else { return 1 }
        // What it sees across at that distance, held upright (the sensor lies on its side, 16:9),
        // and the 60 % of it the code should fill. The other phone shows it about 40 mm wide.
        let across = 2 * Double(nearest) * tan(view * .pi / 360) * 9 / 16
        return max(1, across * 0.6 / 40)
    }
}

/// One look with the camera for the pairing code of another phone: what it makes of each QR code
/// that comes into view. A QR code can be anybody's, so its text is data: the core says whether it
/// is what a phone shows (`remoteScannedCode`), and nothing else is done with it. It is not kept,
/// shown or opened.
public struct PairingScan: Sendable, Equatable {
    /// A QR code that was in view and is of no use here.
    public enum Stranger: Sendable, Equatable {
        case notJarvis
        case otherVersion

        public var text: String {
            switch self {
            case .notJarvis:
                "That QR code is not a pairing code of Jarvis. The other phone shows one in Control, Remote control, Pair a device."
            case .otherVersion: "That code is from another version of Jarvis. Install the same version on both phones."
            }
        }
    }

    public private(set) var stranger: Stranger?
    /// The camera reads the same code several times a second; it counts once.
    private var isOver = false

    public init() {}

    /// The camera read `text`. Returns the pairing code, as it is typed, when that is what it was.
    public mutating func saw(_ text: String) -> Redacted<String>? {
        guard !isOver else { return nil }
        switch remoteScannedCode(text: text) {
        case .code(let code):
            isOver = true
            stranger = nil
            return Redacted(code)
        case .otherVersion: stranger = .otherVersion
        case .notJarvis: stranger = .notJarvis
        }
        return nil
    }
}

/// The row of a phone found on this Wi-Fi, for a device that is not paired yet: what it says and
/// whether a touch does something. It was grey until a code had been typed further down, and did
/// not say so (GAP-10). A device that is paired shows no such list: it has one phone.
public enum FoundPhoneRow: Sendable, Equatable {
    /// No code yet: a touch opens the camera for this phone's.
    case scan
    /// There is a code: a touch pairs with it.
    case pair
    /// This phone is being paired.
    case pairing
    /// Another one is.
    case waiting

    public init(_ phone: RemotePhoneAddress, hasCode: Bool, state: RemoteControllerModel.State) {
        if state.phase == .pairing {
            self = state.address == phone ? .pairing : .waiting
        } else {
            self = hasCode ? .pair : .scan
        }
    }

    /// Under the phone's name.
    public var detail: String {
        switch self {
        case .scan: "Needs the code it shows under Pair a device."
        case .pair: "Pairs with the code below."
        case .pairing: "This takes a few seconds."
        case .waiting: "Another phone is being paired."
        }
    }

    /// At the row's right edge: what a touch does.
    public var action: String? {
        switch self {
        case .scan: "Scan code"
        case .pair: "Pair"
        case .pairing: "Pairing\u{2026}"
        case .waiting: nil
        }
    }

    public var isEnabled: Bool { self == .scan || self == .pair }
}

/// What the white Pair button still waits for: it was grey without a word.
public enum PairingForm {
    /// `nil` when nothing is missing. `listed`: a phone was found on this Wi-Fi.
    public static func missing(hasCode: Bool, hasAddress: Bool, listed: Bool) -> String? {
        switch (hasCode, hasAddress) {
        case (true, true): nil
        case (true, false):
            listed ? "Tap the phone in the list above, or type its address and port." : "Type the address and port that phone shows."
        case (false, true): "Scan or type the code that phone shows."
        case (false, false):
            listed ? "Tap the phone in the list above." : "Type the address and port that phone shows, and scan or type its code."
        }
    }
}
