import AudioToolbox
import AVFoundation
import CallKit
import Foundation
import Speech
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
        let microphone = makeMicrophone()
        let calls = PhoneCalls()
        return VoicePorts(
            recognizer: OnDeviceSpeechRecognizer(microphone: microphone),
            synthesizer: SystemSpeechSynthesizer(),
            wakeWord: KeywordWakeWord(engine: try? JarvisWake(), microphone: microphone,
                                      fallback: RecogniserWakeWord(microphone: microphone)),
            audio: CoordinatedVoiceAudio(coordinator: audio),
            microphone: microphone,
            isInCall: { calls.isOn }
        )
    }

    /// The one microphone. It lives as long as Jarvis, and so do the two observers.
    private static func makeMicrophone() -> Microphone {
        let microphone = Microphone(hardware: PhoneMicrophone(), authorize: { await VoiceAdapters.authorize() }, converter: {
            let sound = WakeSound()
            return { sound.convert($0.buffer) }
        })
        let center = NotificationCenter.default
        _ = center.addObserver(forName: .AVAudioEngineConfigurationChange, object: nil, queue: nil) { [weak microphone] _ in
            microphone?.hardwareChanged()
        }
        _ = center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: nil) { [weak microphone] _ in
            microphone?.servicesWereReset()
        }
        return microphone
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

/// Whether the phone is in a call: iOS tells every app that there is one, and nothing else about
/// it. Asked only while something keeps the microphone from Jarvis.
@MainActor
private final class PhoneCalls {
    private lazy var observer = CXCallObserver()
    nonisolated init() {}
    var isOn: Bool { observer.calls.contains { !$0.hasEnded } }
}

enum MicrophoneError: LocalizedError {
    case noInput

    var errorDescription: String? { "no audio input" }
}

/// One buffer of the microphone's sound. The system makes a new one for every callback and
/// hands it over; from then on it is only read.
struct MicrophoneSound: SoundPiece, @unchecked Sendable {
    let buffer: AVAudioPCMBuffer

    var seconds: Double { Double(buffer.frameLength) / buffer.format.sampleRate }

    var isDead: Bool {
        guard let samples = buffer.floatChannelData else { return false }
        return (0..<Int(buffer.format.channelCount)).allSatisfy { channel in
            UnsafeBufferPointer(start: samples[channel], count: Int(buffer.frameLength)).allSatisfy { $0 == 0 }
        }
    }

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

/// The one microphone, for the wake-word engine and the recogniser.
typealias Microphone = MicrophoneKeeper<PhoneMicrophone>

/// The phone's microphone: an audio engine with a tap on its input. It decides nothing. The keeper
/// says when it runs, and calls it from one thread at a time.
final class PhoneMicrophone: MicrophoneHardware, @unchecked Sendable {
    /// Made for the first listener, not with Jarvis's launch: Ask is drawn without the phone's
    /// audio.
    private var made: AVAudioEngine?

    func listen(_ receive: @escaping @Sendable (MicrophoneSound) -> Void) throws {
        let engine = made ?? AVAudioEngine()
        made = engine
        let input = engine.inputNode
        // With no usable input (a simulator host without a microphone, a route that just
        // went away) the format has no rate or channels, and installing a tap with it
        // raises an Objective-C exception that ends the app. Fail instead.
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw MicrophoneError.noInput }
        input.removeTap(onBus: 0)
        input.installTap(onBus: 0, bufferSize: 1_024, format: format) { buffer, _ in
            receive(MicrophoneSound(buffer: buffer))
        }
        guard !engine.isRunning else { return }
        engine.prepare()
        try engine.start()
    }

    /// (Taking the tap off waits for a callback in flight; what it calls waits for nothing.)
    func rest() { made?.inputNode.removeTap(onBus: 0) }

    func stop() {
        rest()
        made?.stop()
    }

    var isRunning: Bool { made?.isRunning == true }

    func renew() { made = nil }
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
        // Fed on the microphone's sound queue, and before that once from here.
        nonisolated(unsafe) let fed = request
        do {
            // M2: the microphone stopping under this recognition (another input, or found not
            // running) ends it with a failure the core retries.
            try microphone.startRecogniser(ObjectIdentifier(request), { fed.append($0.buffer) }, failed: { [weak self] reason in
                guard let self else { return }
                if self.end() { report(.failed(reason)) }
                self.cancelTask()
            })
        } catch {
            failure = error
        }
        lock.unlock()
        if let failure {
            if end() { report(.failed("The microphone could not start (\(failure.localizedDescription)).")) }
            cancelTask()
        } else if isEnded {
            // Cancelled right after the tap went in: take it down again.
            microphone.stopRecogniser(ObjectIdentifier(request))
            cancelTask()
        }
    }

    /// Ends the audio; the final result follows.
    func finish() {
        request.endAudio()
        microphone.stopRecogniser(ObjectIdentifier(request))
    }

    /// Cancels: nothing more is reported.
    func cancel() {
        _ = end()
        cancelTask()
        microphone.stopRecogniser(ObjectIdentifier(request))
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
        microphone.stopRecogniser(ObjectIdentifier(request))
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
