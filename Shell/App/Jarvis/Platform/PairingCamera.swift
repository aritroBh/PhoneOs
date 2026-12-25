import AVFoundation
import Combine
import SwiftUI
import UIKit
import JarvisKit

/// The camera, for one thing: the pairing code another phone shows. Only `PairingScanSheet` uses
/// it. It runs between `start()` and `stop()`, looks for QR codes and hands over their text; it
/// takes no picture. What a text is, and every sentence, is decided in JarvisKit (`PairingScan`).
/// Mac-only: not compiled on Linux.
///
/// A capture session of Jarvis's own, not VisionKit's `DataScannerViewController`: this one Jarvis
/// starts and stops itself, and tells to leave the app's audio session alone
/// (`automaticallyConfiguresApplicationAudioSession`), through which "Hey Jarvis" listens and by
/// which Jarvis stays awake. Whether a camera without a microphone would touch it has not been seen.
@MainActor
final class PairingCamera: NSObject, ObservableObject {
    @Published private(set) var state = PairingCameraState.asking
    /// The text of each QR code in view, several times a second while it is there.
    let seen = PassthroughSubject<String, Never>()

    /// Set up, started and stopped on `queue`: starting it takes a moment, and the caller waits.
    nonisolated(unsafe) let capture = AVCaptureSession()
    private let queue = DispatchQueue(label: "dev.jarvis.pairing.camera")
    /// On `queue`.
    private nonisolated(unsafe) var isSetUp = false
    private var isWanted = false
    private var watching: Set<AnyCancellable> = []

    override init() {
        super.init()
        for (name, state) in [(AVCaptureSession.wasInterruptedNotification, PairingCameraState.interrupted),
                              (AVCaptureSession.runtimeErrorNotification, .stopped),
                              (AVCaptureSession.interruptionEndedNotification, .looking)] {
            NotificationCenter.default.publisher(for: name, object: capture).receive(on: DispatchQueue.main).sink { [weak self] _ in
                MainActor.assumeIsolated { if self?.isWanted == true { self?.state = state } }
            }.store(in: &watching)
        }
    }

    /// Opens the camera; the first time iOS asks the owner. Where that does not work, `state`
    /// says why. Also for a camera that is open.
    func start() {
        guard !isWanted else { return }
        isWanted = true
        // No test meets iOS's question, and no simulator has a camera.
        if LaunchOptions.current.playground { return state = LaunchOptions.current.gallery.camera }
        guard AVCaptureDevice.default(for: .video) != nil else { return state = .missing }
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: run()
        case .restricted: state = .restricted
        case .notDetermined:
            state = .asking
            Task {
                let allowed = await AVCaptureDevice.requestAccess(for: .video)
                // The question takes Jarvis out of the front, so `stop()` has been called, and
                // `start()` comes when it is back; or it did not, and it goes on here.
                guard isWanted else { return }
                if allowed { run() } else { state = .denied }
            }
        default: state = .denied
        }
    }

    func stop() {
        isWanted = false
        queue.async { [self] in if capture.isRunning { capture.stopRunning() } }
    }

    private func run() {
        state = .looking
        queue.async { [self] in
            if !isSetUp {
                guard setUp() else {
                    Task { @MainActor in state = .missing }
                    return
                }
                zoomIn()
            }
            capture.startRunning()
        }
    }

    /// Once, on `queue`: the camera in, QR codes out, no sound.
    private nonisolated func setUp() -> Bool {
        capture.beginConfiguration()
        defer { capture.commitConfiguration() }
        capture.automaticallyConfiguresApplicationAudioSession = false
        let output = AVCaptureMetadataOutput()
        guard let device = AVCaptureDevice.default(for: .video), let input = try? AVCaptureDeviceInput(device: device),
              capture.canAddInput(input), capture.canAddOutput(output) else { return false }
        capture.addInput(input)
        capture.addOutput(output)
        // An output that is asked for a kind it does not have ends the app.
        guard output.availableMetadataObjectTypes.contains(.qr) else { return false }
        output.setMetadataObjectsDelegate(self, queue: .main)
        output.metadataObjectTypes = [.qr]
        isSetUp = true
        return true
    }

    /// On `queue`, once the session has settled on a format: that sets the zoom back.
    private nonisolated func zoomIn() {
        guard let device = (capture.inputs.first as? AVCaptureDeviceInput)?.device, (try? device.lockForConfiguration()) != nil else { return }
        defer { device.unlockForConfiguration() }
        let zoom = PairingCameraState.zoom(nearest: device.minimumFocusDistance, view: Double(device.activeFormat.videoFieldOfView))
        device.videoZoomFactor = min(CGFloat(zoom), device.activeFormat.videoMaxZoomFactor)
    }
}

extension PairingCamera: AVCaptureMetadataOutputObjectsDelegate {
    /// On the main queue (`setUp`). A QR code that holds no text is somebody else's all the same.
    nonisolated func metadataOutput(_ output: AVCaptureMetadataOutput, didOutput objects: [AVMetadataObject], from connection: AVCaptureConnection) {
        let texts = objects.map { ($0 as? AVMetadataMachineReadableCodeObject)?.stringValue ?? "" }
        MainActor.assumeIsolated { texts.forEach { seen.send($0) } }
    }
}

/// What the camera sees.
struct PairingCameraPicture: UIViewRepresentable {
    let capture: AVCaptureSession

    final class Picture: UIView {
        override class var layerClass: AnyClass { AVCaptureVideoPreviewLayer.self }
    }

    func makeUIView(context: Context) -> Picture {
        let view = Picture()
        let layer = view.layer as? AVCaptureVideoPreviewLayer
        layer?.session = capture
        layer?.videoGravity = .resizeAspectFill
        return view
    }

    func updateUIView(_ view: Picture, context: Context) {}
}
