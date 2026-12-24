/// What the pairing sheet says when its code is gone and nobody waits for a confirmation.
public enum PairingEnd {
    /// `before`, `now`: the ids of the paired devices when the sheet opened, and now.
    public static func text(before: Set<String>, now: Set<String>) -> String {
        now.isSubset(of: before)
            ? "No device was added, and this code no longer works. Close this and tap Pair a device for a new one."
            : "Done. The device is paired, and the code no longer works."
    }
}
