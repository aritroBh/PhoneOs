import Foundation

/// `location_now` over `LocationPort`.
struct LocationTools {
    let port: any LocationPort

    func now(_ arguments: NativeArguments) async throws -> String {
        let wanted = try arguments.flag("coordinates")
        let place = try await port.current()
        let accuracy = "within \(Int(max(1, place.accuracy.isFinite ? place.accuracy : 0).rounded())) m"
        // Coordinates say more than a place's name (which house, which room of a hospital):
        // only when they were asked for.
        let coordinates = wanted ? "\(degrees(place.latitude)), \(degrees(place.longitude))" : nil
        guard let name = place.name.map({ PlainText.line($0, max: 160) }), !name.isEmpty else {
            return "Apple's map service gave no name for this place (\(accuracy))\(coordinates.map { "; it is at \($0)" } ?? "; its coordinates are known")."
        }
        return "\(name)\(coordinates.map { "; \($0)" } ?? "") (\(accuracy))."
    }

    /// Five decimals are about a metre.
    private func degrees(_ value: Double) -> String { String(format: "%.5f", locale: Locale(identifier: "en_US_POSIX"), value) }
}

/// `device_status` over `DevicePort`.
struct DeviceTools {
    let port: any DevicePort

    func status(_: NativeArguments) async throws -> String {
        let state = await port.state()
        let power = switch state.power {
        case .charging: ", charging"
        case .full: ", full, on power"
        case .battery: ", not charging"
        case .unknown: ""
        }
        let battery = state.batteryPercent.map { "Battery \(min(max($0, 0), 100)) %\(power)" } ?? "Battery level not known\(power)"
        let storage = switch (state.freeBytes, state.totalBytes) {
        case (let free?, let total?): "\(gigabytes(free)) GB of \(gigabytes(total)) GB free"
        case (let free?, nil): "\(gigabytes(free)) GB free"
        case (nil, _): "free storage not known"
        }
        return "\(battery); Low Power Mode \(state.lowPowerMode ? "on" : "off"); \(storage)."
    }

    /// As Settings counts them: thousands, not 1,024; one decimal under 10.
    private func gigabytes(_ bytes: Int64) -> String {
        let gb = Double(max(0, bytes)) / 1_000_000_000
        return gb < 10 ? String(format: "%.1f", locale: Locale(identifier: "en_US_POSIX"), gb) : String(Int(gb.rounded()))
    }
}
