import SwiftUI
import JarvisKit

/// Reads the pairing code off the other phone's screen. It closes by itself once it has the code;
/// any other QR code only gets a sentence.
struct PairingScanSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    @StateObject private var camera = PairingCamera()
    @State private var scan = PairingScan()
    let found: (Redacted<String>) -> Void

    private var isLooking: Bool {
        PairingCameraState.mayLook(inFront: model.appIsActive, taskRuns: model.isRunning, asks: model.prompt != nil)
    }
    private var state: PairingCameraState { model.isRunning ? .paused : camera.state }

    var body: some View {
        SheetPage(detents: [.large]) {
            Chip(text: "Scan the code", icon: .qrCode, foreground: Theme.textSoft, fill: Theme.raisedHigh)
            // Above the sentence, which at the largest text size would push it off the screen. There
            // before the camera starts: a picture that is added later makes the screen wait. Gone as
            // soon as Jarvis leaves the front: the app switcher would show the code it last saw.
            if state == .looking || state == .asking {
                PairingCameraPicture(capture: camera.capture)
                    .aspectRatio(1, contentMode: .fit)
                    .clipShape(RoundedRectangle(cornerRadius: Theme.radiusElement, style: .continuous))
                    .opacity(isLooking ? 1 : 0)
                    .accessibilityHidden(true)
            }
            Text(state.text)
                .font(Theme.body)
                .foregroundStyle(Theme.textPrimary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("controller.scan.note")
            if let stranger = scan.stranger {
                Text(stranger.text)
                    .font(Theme.body)
                    .foregroundStyle(Theme.warning)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("controller.scan.stranger")
            }
            if state.opensSettings {
                Button("Open Settings") { model.openPhoneSettings() }
                    .buttonStyle(SecondaryButtonStyle())
                    .accessibilityIdentifier("controller.scan.settings")
            }
            if model.launch.playground { qa }
        } buttons: {
            Button("Type the code instead") { dismiss() }
                .buttonStyle(SecondaryButtonStyle())
                .accessibilityIdentifier("controller.scan.close")
        }
        .onChange(of: isLooking, initial: true) { _, looking in
            if looking { camera.start() } else { camera.stop() }
        }
        .onDisappear { camera.stop() }
        .onReceive(camera.seen) { read($0) }
        .onChange(of: state) { _, now in announce(now.text) }
        .onChange(of: scan.stranger) { _, stranger in if let stranger { announce(stranger.text) } }
    }

    private func read(_ text: String) {
        guard isLooking, let code = scan.saw(text) else { return }
        camera.stop()
        announce("Code read.")
        dismiss()
        found(code)
    }

    /// UI tests: what the camera would have read.
    private var qa: some View {
        AdaptiveStack {
            Button("Another QR code (QA)") { read("https://example.org/menu") }
                .accessibilityIdentifier("controller.scan.qa.other")
            Button("This phone's code (QA)") { read(model.pairingPayloadForQA()) }
                .accessibilityIdentifier("controller.scan.qa.ours")
        }
        .buttonStyle(SecondaryButtonStyle())
    }
}
