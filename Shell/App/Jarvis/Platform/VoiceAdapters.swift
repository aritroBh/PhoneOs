import AudioToolbox
import AVFoundation
import Foundation
import Speech
import UIKit
import JarvisCore
import JarvisKit

// The app's voice adapters: the IO behind `VoicePorts`. They decide nothing (the core's
// `JarvisVoice` reads every transcript and composes every line); they listen, speak and
// report. Mac-only: not compiled on Linux.
//
// - Recognition is on-device only (`requiresOnDeviceRecognition = true`). Where the device
//   or the language cannot recognise on-device, voice is unavailable: there is no fallback
//   to server recognition, ever.
// - The wake word is the keyword engine of the core (`KeywordWakeWord`): it hears the
//   microphone, and the recogniser runs only after it. Where the engine cannot run, the
//   recogniser listens continuously instead (`RecogniserWakeWord`), as before it existed.
// - The audio session is shared with what keeps Jarvis awake: voice asks
//   `AudioSessionCoordinator` for it (`CoordinatedVoiceAudio`) and never touches it itself.

enum VoiceAdapters {
    /// The ports over the real microphone and synthesiser, and the shared audio session.
    static func ports(audio: AudioSessionCoordinator) -> VoicePorts {
        let microphone = Microphone()
        return VoicePorts(
            recognizer: OnDeviceSpeechRecognizer(microphone: microphone),
            synthesizer: SystemSpeechSynthesizer(),
            wakeWord: KeywordWakeWord(engine: try? JarvisWake(), microphone: microphone,
                                      fallback: RecogniserWakeWord(microphone: microphone)),
            audio: CoordinatedVoiceAudio(coordinator: audio, beforeGivingUp: { microphone.sessionEnds() })
        )
    }

    /// The recogniser for the wake phrases and the stop words (English).
    static let locale = Locale(identifier: "en-US")

    /// Whether the owner has allowed both already (nothing is asked).
    static var isAuthorized: Bool {
        SFSpeechRecognizer.authorizationStatus() == .authorized
            && AVAudioApplication.shared.recordPermission == .granted
    }

    /// Asks for speech recognition and the microphone (once each; the system remembers).
    static func authorize() async -> Bool {
        let speech: Bool = await withCheckedContinuation { continuation in
            SFSpeechRecognizer.requestAuthorization { continuation.resume(returning: $0 == .authorized) }
        }
        guard speech else { return false }
        return await AVAudioApplication.requestRecordPermission()
    }
}

enum MicrophoneError: LocalizedError {
    case noInput

    var errorDescription: String? { "no audio input" }
}

/// One buffer of the microphone's sound. The system makes a new one for every callback and
/// hands it over; from then on it is only read.
struct MicrophoneSound: @unchecked Sendable {
    let buffer: AVAudioPCMBuffer

    /// The sound without its first `seconds`; whole when it cannot be cut (the hardware's format
    /// is one row of 32-bit numbers a channel, never anything else so far).
    func without(first seconds: Double) -> MicrophoneSound {
        let skip = Int(seconds * buffer.format.sampleRate)
        let left = Int(buffer.frameLength) - skip
        guard skip > 0, left > 0, !buffer.format.isInterleaved, let from = buffer.floatChannelData,
              let rest = AVAudioPCMBuffer(pcmFormat: buffer.format, frameCapacity: AVAudioFrameCount(left)),
              let to = rest.floatChannelData else { return self }
        rest.frameLength = AVAudioFrameCount(left)
        for channel in 0..<Int(buffer.format.channelCount) {
            to[channel].update(from: from[channel] + skip, count: left)
        }
        return MicrophoneSound(buffer: rest)
    }
}

/// The one microphone tap, for the wake-word engine and the recogniser. They never listen at
/// once (the core never asks for both); whoever started last owns it. `MicrophoneRoute` says
/// who is given the sound, and keeps what was said between the wake phrase and the
/// recogniser's start.
///
/// The hardware runs while somebody listens. With another app in front it also runs between
/// two listeners, until the audio session is given up (`sessionEnds`): iOS lets an app go on
/// recording there, but not begin.
///
/// M3, no deadlock with the audio thread: `removeTap` and `engine.stop()` wait for a tap
/// callback in flight to return, so the callback must never wait for a lock that a thread
/// calling them holds. It takes none: it puts the buffer on `sound`, a serial queue, and
/// returns. `engineLock` serializes the engine calls themselves.
///
/// M2, no silent dead microphone: when the engine's configuration changes (a route or format
/// change, another app taking the input) the engine stops and the tap feeds nothing. The wake
/// word goes on with the new input at once; a recognition ends with a failure, which the core
/// retries (its request has one format). The same when a check every second finds the engine
/// not running.
final class Microphone: WakeMicrophone, @unchecked Sendable {
    private enum Listener: Equatable {
        case wake(UInt64)
        case recognition(ObjectIdentifier)
    }

    private let route = MicrophoneRoute<MicrophoneSound>(cut: { $0.without(first: $1) })
    /// Every buffer goes through here, one at a time and in order.
    private let sound = DispatchQueue(label: "dev.jarvis.microphone.sound", qos: .userInitiated)
    /// Puts the hardware right after it stopped by itself.
    private let repair = DispatchQueue(label: "dev.jarvis.microphone.repair", qos: .userInitiated)
    /// Serializes the engine calls and guards the three below. Never taken by the tap callback.
    private let engineLock = NSLock()
    /// Made for the first listener, not with Jarvis's launch: Ask is drawn without the phone's
    /// audio.
    private var made: AVAudioEngine?
    /// The tap is installed.
    private var tapped = false
    /// While the hardware runs: checks every second that it still does (M2).
    private var watchdog: DispatchSourceTimer?
    /// Guards the three below. Held for a few instructions only.
    private let lock = NSLock()
    private var listener: Listener?
    /// Called (once) when the hardware stops under the listener.
    private var onFailure: (@Sendable (String) -> Void)?
    private var inBackground = false
    private var observers: [NSObjectProtocol] = []

    init() {
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: .AVAudioEngineConfigurationChange, object: nil, queue: nil) { [weak self] _ in
                self?.hardwareStopped("The audio input changed.")
            },
            center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: nil) { [weak self] _ in
                self?.renewEngine()
            },
            center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: nil) { [weak self] _ in
                self?.setInBackground(true)
            },
            center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: nil) { [weak self] _ in
                self?.setInBackground(false)
            },
        ]
    }

    deinit {
        for observer in observers { NotificationCenter.default.removeObserver(observer) }
    }

    // MARK: - The recogniser

    /// Feeds `request` from the microphone, first with what was said right after a wake phrase
    /// that was just heard; `onFailure` is called (once, from any thread) if the hardware
    /// stops while it is being fed.
    func start(feeding request: SFSpeechAudioBufferRecognitionRequest,
               onFailure: @escaping @Sendable (String) -> Void) throws {
        // Fed on the sound queue, and before that once from here, under the route's lock.
        nonisolated(unsafe) let fed = request
        try listen(.recognition(ObjectIdentifier(request)), onFailure) {
            route.startRecogniser { fed.append($0.buffer) }
        }
    }

    /// Stops feeding `request` if it is the one being fed.
    func stop(_ request: SFSpeechAudioBufferRecognitionRequest) {
        end(.recognition(ObjectIdentifier(request))) {
            route.stop()
            return false
        }
    }

    // MARK: - The wake word

    func authorize() async -> Bool { await VoiceAdapters.authorize() }

    func startWake(id: UInt64, sound: @escaping @Sendable (Data) -> Void,
                   failed: @escaping @Sendable (String) -> Void) throws {
        let converter = WakeSound()
        try listen(.wake(id), { [weak self] reason in
            self?.stopWake(id: id, hearFrom: nil)
            failed(reason)
        }, { [route] in
            route.startEngine(id: id) { piece in
                if let data = converter.convert(piece.buffer) { sound(data) }
            }
        })
    }

    func stopWake(id: UInt64, hearFrom: Double?) {
        end(.wake(id)) { route.stopEngine(id: id, hearFrom: hearFrom) }
    }

    // MARK: - The hardware

    /// The audio session is about to be given up: nobody listening, the hardware stops.
    func sessionEnds() {
        engineLock.lock()
        defer { engineLock.unlock() }
        guard lock.withLock({ listener == nil }) else { return }
        route.stop()
        takeDown()
    }

    /// `who` listens from now on, through `begin`.
    private func listen(_ who: Listener, _ onFailure: @escaping @Sendable (String) -> Void,
                        _ begin: () -> Void) throws {
        engineLock.lock()
        defer { engineLock.unlock() }
        lock.withLock {
            listener = who
            self.onFailure = onFailure
        }
        begin()
        do {
            try run()
        } catch {
            lock.withLock {
                listener = nil
                self.onFailure = nil
            }
            route.stop()
            takeDown()
            throw error
        }
    }

    /// `who` stops listening, through `finish`, which returns whether the sound is wanted all
    /// the same (a wake phrase was heard and the recogniser is about to start). Nothing
    /// happens when somebody else listens by now.
    private func end(_ who: Listener, _ finish: () -> Bool) {
        engineLock.lock()
        defer { engineLock.unlock() }
        let mine: Bool = lock.withLock {
            guard listener == who else { return false }
            listener = nil
            onFailure = nil
            return true
        }
        guard mine else { return }
        if !finish() { rest() }
    }

    /// The engine; with `engineLock` held.
    private func engine() -> AVAudioEngine {
        if let made { return made }
        let engine = AVAudioEngine()
        made = engine
        return engine
    }

    /// The hardware runs and the tap is in. With `engineLock` held.
    private func run() throws {
        let engine = engine()
        if tapped && engine.isRunning { return }
        let input = engine.inputNode
        // With no usable input (a simulator host without a microphone, a route that just
        // went away) the format has no rate or channels, and installing a tap with it
        // raises an Objective-C exception that ends the app. Fail instead.
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else {
            throw MicrophoneError.noInput
        }
        input.removeTap(onBus: 0)
        input.installTap(onBus: 0, bufferSize: 1_024, format: format) { [weak self] buffer, _ in
            self?.heard(MicrophoneSound(buffer: buffer))
        }
        tapped = true
        if !engine.isRunning {
            engine.prepare()
            try engine.start()
        }
        if watchdog == nil {
            let timer = DispatchSource.makeTimerSource(queue: repair)
            timer.schedule(deadline: .now() + 1, repeating: 1)
            timer.setEventHandler { [weak self] in self?.checkRunning() }
            timer.resume()
            watchdog = timer
        }
    }

    /// Nobody listens: the hardware stops, unless another app is in front (see above). With
    /// `engineLock` held.
    private func rest() {
        if !lock.withLock({ inBackground }) { takeDown() }
    }

    /// With `engineLock` held; waits for a tap callback in flight (see M3 above).
    private func takeDown() {
        watchdog?.cancel()
        watchdog = nil
        made?.inputNode.removeTap(onBus: 0)
        tapped = false
        made?.stop()
    }

    /// The system's audio service restarted: an engine made before never runs again. Who
    /// listened is told by the audio session (an interruption that is over at once).
    private func renewEngine() {
        engineLock.lock()
        defer { engineLock.unlock() }
        watchdog?.cancel()
        watchdog = nil
        tapped = false
        made = nil
    }

    /// The tap's callback. It waits for nothing (M3).
    private func heard(_ piece: MicrophoneSound) {
        sound.async { [weak self] in self?.deliver(piece) }
    }

    private func deliver(_ piece: MicrophoneSound) {
        let waited = route.isWanted
        route.deliver(piece, seconds: Double(piece.buffer.frameLength) / piece.buffer.format.sampleRate)
        // A wake phrase was heard and the recogniser never came.
        if waited && !route.isWanted { restIfNobodyListens() }
    }

    private func restIfNobodyListens() {
        engineLock.lock()
        defer { engineLock.unlock() }
        if lock.withLock({ listener == nil }) && !route.isWanted { rest() }
    }

    private func setInBackground(_ yes: Bool) {
        lock.withLock { inBackground = yes }
        // Back in front: the hardware does not run for nobody.
        if !yes { repair.async { [weak self] in self?.restIfNobodyListens() } }
    }

    /// The hardware stopped by itself.
    private func hardwareStopped(_ reason: String) {
        repair.async { [weak self] in
            guard let self else { return }
            let goesOn: Bool = self.engineLock.withLock {
                switch self.lock.withLock({ self.listener }) {
                case .wake: (try? self.run()) != nil
                case .recognition: self.made?.isRunning == true
                case nil: true
                }
            }
            if goesOn { return }
            let failure: (@Sendable (String) -> Void)? = self.lock.withLock {
                let failure = self.onFailure
                self.onFailure = nil
                return failure
            }
            failure?(reason)
        }
    }

    /// Somebody listens but the engine is not running.
    private func checkRunning() {
        let stopped = lock.withLock { listener != nil } && !engineLock.withLock { made?.isRunning == true }
        if stopped { hardwareStopped("The microphone stopped.") }
    }
}

/// The hardware's sound as the wake-word engine hears it: 16 kHz, one channel, 16-bit. Used by
/// one arming, on the microphone's sound queue only.
private final class WakeSound: @unchecked Sendable {
    /// Gives the converter its one buffer once.
    private final class Once: @unchecked Sendable {
        private var buffer: AVAudioPCMBuffer?
        init(_ buffer: AVAudioPCMBuffer) { self.buffer = buffer }
        func take() -> AVAudioPCMBuffer? {
            defer { buffer = nil }
            return buffer
        }
    }

    private let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)
    private var converter: AVAudioConverter?

    func convert(_ buffer: AVAudioPCMBuffer) -> Data? {
        guard let target else { return nil }
        // The input can change under it (headphones): then so does the format.
        if converter?.inputFormat != buffer.format { converter = AVAudioConverter(from: buffer.format, to: target) }
        // A little more than the ratio gives: the converter may hand out what it held back.
        let frames = Double(buffer.frameLength) * target.sampleRate / buffer.format.sampleRate + 64
        guard let converter, let out = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: AVAudioFrameCount(frames)) else { return nil }
        let once = Once(buffer)
        var error: NSError?
        let status = converter.convert(to: out, error: &error) { _, status in
            let next = once.take()
            status.pointee = next == nil ? .noDataNow : .haveData
            return next
        }
        guard status != .error, out.frameLength > 0, let samples = out.int16ChannelData else { return nil }
        return Data(bytes: samples[0], count: Int(out.frameLength) * MemoryLayout<Int16>.size)
    }
}

/// One on-device recognition of one utterance, reporting through `report`.
final class Recognition: @unchecked Sendable {
    enum Result {
        case partial(String)
        case final(String)
        case failed(String)
    }

    private let microphone: Microphone
    private let request = SFSpeechAudioBufferRecognitionRequest()
    private let lock = NSLock()
    /// Guarded by `lock`. The recogniser is kept for the life of its task (a task whose
    /// recogniser is released can end early or never report).
    private var recognizer: SFSpeechRecognizer?
    private var task: SFSpeechRecognitionTask?
    private var ended = false

    init(microphone: Microphone) {
        self.microphone = microphone
    }

    /// Starts; `report` is called from the recogniser's queue, at most one `.final` or
    /// `.failed`, and nothing after `cancel()`. A recognition cancelled before (or while) it
    /// starts never touches the microphone: `ended` is checked under the lock before the tap
    /// is installed, the tap is installed under the same lock, and checked again after.
    func start(report: @escaping @Sendable (Result) -> Void) {
        guard !isEnded else { return }
        guard let recognizer = SFSpeechRecognizer(locale: VoiceAdapters.locale),
              recognizer.isAvailable, recognizer.supportsOnDeviceRecognition else {
            if end() { report(.failed("On-device speech recognition is not available.")) }
            return
        }
        // On-device only: never server recognition.
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true
        request.addsPunctuation = true
        // The name people call Jarvis by; without the hint it is often written otherwise.
        request.contextualStrings = ["Hey Jarvis", "Jarvis"]
        let task = recognizer.recognitionTask(with: request) { [weak self] result, error in
            guard let self else { return }
            if let result, result.isFinal {
                if self.end() { report(.final(result.bestTranscription.formattedString)) }
                self.release()
            } else if let result {
                if !self.isEnded { report(.partial(result.bestTranscription.formattedString)) }
            } else if let error {
                if self.end() { report(.failed(error.localizedDescription)) }
                self.release()
            }
        }
        lock.lock()
        guard !ended else {
            lock.unlock()
            task.cancel()
            return
        }
        self.recognizer = recognizer
        self.task = task
        var failure: (any Error)?
        do {
            // M2: the engine stopping under this recognition (a configuration change, or
            // found not running) ends it with a failure the core retries.
            try microphone.start(feeding: request) { [weak self] reason in
                guard let self else { return }
                if self.end() { report(.failed(reason)) }
                self.cancelTask()
            }
        } catch {
            failure = error
        }
        lock.unlock()
        if let failure {
            if end() { report(.failed("The microphone could not start (\(failure.localizedDescription)).")) }
            cancelTask()
        } else if isEnded {
            // Cancelled right after the tap went in: take it down again.
            microphone.stop(request)
            cancelTask()
        }
    }

    /// Ends the audio; the final result follows.
    func finish() {
        request.endAudio()
        microphone.stop(request)
    }

    /// Cancels: nothing more is reported.
    func cancel() {
        _ = end()
        cancelTask()
        microphone.stop(request)
    }

    /// Cancels the task and releases it and the recogniser (nothing more is wanted of them).
    private func cancelTask() {
        lock.lock()
        let task = self.task
        self.task = nil
        recognizer = nil
        lock.unlock()
        task?.cancel()
    }

    /// The task has ended by itself (final or failed): it and the recogniser are released.
    private func release() {
        lock.lock()
        task = nil
        recognizer = nil
        lock.unlock()
    }

    private var isEnded: Bool {
        lock.lock()
        defer { lock.unlock() }
        return ended
    }

    /// Marks the end; `true` the first time.
    private func end() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if ended { return false }
        ended = true
        microphone.stop(request)
        return true
    }
}

final class OnDeviceSpeechRecognizer: SpeechRecognizing, @unchecked Sendable {
    private let microphone: Microphone
    private let stream: AsyncStream<SpeechRecognitionEvent>
    private let sink: AsyncStream<SpeechRecognitionEvent>.Continuation
    private let lock = NSLock()
    private var current: (id: UInt64, recognition: Recognition)?

    init(microphone: Microphone) {
        self.microphone = microphone
        (stream, sink) = AsyncStream.makeStream(of: SpeechRecognitionEvent.self)
    }

    func isAvailable() async -> Bool {
        let readiness = VoiceAdapters.readiness()
        return readiness == .ready || readiness == .notAsked
    }

    func readiness() async -> VoiceReadiness { VoiceAdapters.readiness() }

    func prepare() async { _ = await VoiceAdapters.authorize() }

    func events() -> AsyncStream<SpeechRecognitionEvent> { stream }

    func start(id: UInt64) async {
        // Registered before the permission await, so a `stop(id)` in that window wins (it
        // clears `current` and cancels the recognition, which then never starts).
        let recognition = Recognition(microphone: microphone)
        let previous = swap((id, recognition))
        previous?.recognition.cancel()
        let allowed = await VoiceAdapters.authorize()
        guard isCurrent(id, recognition) else { return }
        guard allowed else {
            _ = clear(id)
            recognition.cancel()
            sink.yield(.failed(id: id, reason: "Speech recognition or the microphone is not allowed."))
            return
        }
        let sink = sink
        recognition.start { result in
            switch result {
            case .partial(let text): sink.yield(.partial(id: id, text: text))
            case .final(let text): sink.yield(.final(id: id, text: text))
            case .failed(let reason): sink.yield(.failed(id: id, reason: reason))
            }
        }
    }

    func finish(id: UInt64) async {
        let recognition = lock.withLock { current?.id == id ? current?.recognition : nil }
        recognition?.finish()
    }

    func stop(id: UInt64) async {
        let recognition: Recognition? = lock.withLock {
            guard current?.id == id else { return nil }
            let recognition = current?.recognition
            current = nil
            return recognition
        }
        recognition?.cancel()
    }

    private func swap(_ next: (id: UInt64, recognition: Recognition)?) -> (id: UInt64, recognition: Recognition)? {
        lock.lock()
        defer { lock.unlock() }
        let previous = current
        current = next
        return previous
    }

    private func isCurrent(_ id: UInt64, _ recognition: Recognition) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return current?.id == id && current?.recognition === recognition
    }

    /// Forgets recognition `id` if it is the current one.
    private func clear(_ id: UInt64) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        guard current?.id == id else { return false }
        current = nil
        return true
    }
}

/// The wake word without the keyword engine: the on-device recogniser listening continuously
/// while armed. Each utterance is reported as transcripts of arming `id`; the core reads the
/// wake phrase from them. The fallback of `KeywordWakeWord`.
final class RecogniserWakeWord: WakeWordDetecting, @unchecked Sendable {
    private let microphone: Microphone
    private let stream: AsyncStream<WakeWordEvent>
    private let sink: AsyncStream<WakeWordEvent>.Continuation
    private let lock = NSLock()
    private var armedId: UInt64?
    private var recognition: Recognition?

    init(microphone: Microphone) {
        self.microphone = microphone
        (stream, sink) = AsyncStream.makeStream(of: WakeWordEvent.self)
    }

    func events() -> AsyncStream<WakeWordEvent> { stream }

    func arm(id: UInt64) async {
        // Armed before the permission await, so a `disarm(id)` in that window wins.
        lock.withLock { armedId = id }
        let allowed = await VoiceAdapters.authorize()
        let still: Bool = lock.withLock {
            let still = armedId == id
            if still && !allowed { armedId = nil }
            return still
        }
        guard still else { return }
        guard allowed else {
            sink.yield(.failed(id: id, reason: "Speech recognition or the microphone is not allowed."))
            return
        }
        listen(id)
    }

    func disarm(id: UInt64) async {
        let recognition: Recognition? = lock.withLock {
            guard armedId == id else { return nil }
            armedId = nil
            let recognition = self.recognition
            self.recognition = nil
            return recognition
        }
        recognition?.cancel()
    }

    /// One utterance; the next starts when it ends, while still armed.
    private func listen(_ id: UInt64) {
        let recognition = Recognition(microphone: microphone)
        lock.lock()
        guard armedId == id else {
            lock.unlock()
            return
        }
        let previous = self.recognition
        self.recognition = recognition
        lock.unlock()
        previous?.cancel()
        // Disarmed meanwhile: this recognition never starts (a disarm after this check
        // cancels it, and a cancelled recognition never touches the microphone).
        lock.lock()
        let still = armedId == id && self.recognition === recognition
        lock.unlock()
        guard still else { return }
        let sink = sink
        recognition.start { [weak self] result in
            switch result {
            case .partial(let text):
                sink.yield(.partial(id: id, text: text))
            case .final(let text):
                sink.yield(.final(id: id, text: text))
                self?.listen(id)
            case .failed(let reason):
                // The core arms it again after its retry delay.
                sink.yield(.failed(id: id, reason: reason))
            }
        }
    }
}

/// `AVSpeechSynthesizer`; every utterance's end (finished or cancelled) is reported by id.
final class SystemSpeechSynthesizer: NSObject, SpeechSynthesizing, AVSpeechSynthesizerDelegate, @unchecked Sendable {
    /// Made for the first words, not with Jarvis's launch. Used on the main actor only.
    @MainActor private var made: AVSpeechSynthesizer?
    private let stream: AsyncStream<UInt64>
    private let sink: AsyncStream<UInt64>.Continuation
    private let lock = NSLock()
    private var ids: [ObjectIdentifier: UInt64] = [:]
    private var observer: (any NSObjectProtocol)?

    override init() {
        (stream, sink) = AsyncStream.makeStream(of: UInt64.self)
        super.init()
        observer = NotificationCenter.default.addObserver(
            forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: nil
        ) { [weak self] _ in
            Task { @MainActor [weak self] in self?.renew() }
        }
    }

    deinit {
        if let observer { NotificationCenter.default.removeObserver(observer) }
    }

    /// The system's audio service restarted: a synthesiser made before never speaks again, and
    /// never says that a line has ended. (The core has dropped its lines: the restart reads as
    /// an interruption.)
    @MainActor private func renew() {
        made = nil
        lock.withLock { ids = [:] }
    }

    @MainActor private func synthesizer() -> AVSpeechSynthesizer {
        if let made { return made }
        let synthesizer = AVSpeechSynthesizer()
        synthesizer.delegate = self
        // The app's audio session is used as configured (`AudioSessionCoordinator`).
        synthesizer.usesApplicationAudioSession = true
        made = synthesizer
        return synthesizer
    }

    func events() -> AsyncStream<UInt64> { stream }

    func speak(_ text: String, id: UInt64) async {
        // The utterance is made on the main actor, where the synthesiser takes it: it is
        // not Sendable and never crosses.
        await MainActor.run {
            let utterance = AVSpeechUtterance(string: text)
            utterance.voice = AVSpeechSynthesisVoice(language: "en-US")
            lock.withLock { ids[ObjectIdentifier(utterance)] = id }
            synthesizer().speak(utterance)
        }
    }

    func stopSpeaking() async {
        _ = await MainActor.run { made?.stopSpeaking(at: .immediate) }
    }

    func playCue(_ cue: VoiceCueSound) async {
        // The system's begin and end recording sounds.
        AudioServicesPlaySystemSound(cue == .listening ? 1113 : 1114)
    }

    private func ended(_ utterance: AVSpeechUtterance) {
        lock.lock()
        let id = ids.removeValue(forKey: ObjectIdentifier(utterance))
        lock.unlock()
        if let id { sink.yield(id) }
    }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        ended(utterance)
    }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) {
        ended(utterance)
    }
}
