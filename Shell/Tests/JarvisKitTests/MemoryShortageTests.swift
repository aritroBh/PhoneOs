import Foundation
import Testing
@testable import JarvisKit

/// "This task became slow because this iPhone had too little free memory": said when it is true, and
/// never of a phone that is slow for another reason (`MemoryShortage`).
@Suite("Models on the phone: was memory the reason why a task became slow")
struct MemoryShortageTests {
    /// Recorded on a Linux computer, 25 December 2026: Qwen3.5 4B, two threads, 150 new tokens a
    /// step. After the fourth step the process was allowed 1,800 MB, of the 3,100 it had, so the
    /// system dropped pages of the model like iOS does. A read took about a millisecond.
    static let linux = [
        reply(34, ms: 9_530, waits: 3, prompt: 9_240), reply(34, ms: 9_910, waits: 0, prompt: 8_220),
        reply(48, ms: 13_780, waits: 0, prompt: 8_840), reply(48, ms: 13_810, waits: 0, prompt: 8_160),
        reply(48, ms: 181_660, waits: 157_142, prompt: 12_010), reply(34, ms: 138_530, waits: 111_277, prompt: 15_990),
        reply(48, ms: 174_790, waits: 166_351, prompt: 10_310),
    ]

    /// Others' numbers of an iPhone 17 Pro (docs/research/iphone/memory.md): the first and the last 24
    /// tokens of a long run, 215 and 2,117 ms and 326 and 57,763 waits each. A read took 0.03 ms.
    private static let quickOnPhone = reply(24, ms: 24 * 215, waits: 24 * 326)
    private static let shortOnPhone = reply(24, ms: 24 * 2_117, waits: 24 * 57_763)

    private static func reply(_ tokens: Int, ms: Int, waits: Int, prompt: Int = 2_000, rested: Int = 0) -> ModelCost {
        ModelCost(newTokens: 150, keptTokens: 607, replyTokens: tokens, promptMs: prompt, replyMs: ms, waitedMs: rested, pageReads: waits)
    }

    private static func times(_ count: Int, _ cost: ModelCost) -> [ModelCost] { Array(repeating: cost, count: count) }

    @Test("it was: the numbers of a computer short of memory, and those of an iPhone")
    func shortage() {
        #expect(MemoryShortage.madeSlow(Self.linux))
        #expect(MemoryShortage.madeSlow(Self.times(3, Self.quickOnPhone) + Self.times(3, Self.shortOnPhone)))
        // The first step can find the model on its way into memory: it is not the measure then.
        #expect(MemoryShortage.madeSlow([Self.shortOnPhone] + Self.times(2, Self.quickOnPhone) + Self.times(3, Self.shortOnPhone)))
        // It got better in between.
        #expect(MemoryShortage.madeSlow(Self.times(3, Self.quickOnPhone) + Self.times(3, Self.shortOnPhone) + Self.times(3, Self.quickOnPhone)))
    }

    @Test("a phone that is slow all the time, hot or busy behind another app is not told that its memory was short")
    func otherReasons() {
        let quick = Self.times(3, Self.quickOnPhone)
        // Slow from the first step on, for whatever reason.
        #expect(!MemoryShortage.madeSlow(Self.times(20, Self.shortOnPhone)))
        #expect(!MemoryShortage.madeSlow(Self.slowComputer))
        // Heat: a quarter slower by others' measurements; here also four and twelve times (as slow
        // as others saw apps behind another one without sound), with as many waits as before.
        for percent in [125, 400, 1_200] {
            #expect(!MemoryShortage.madeSlow(quick + Self.times(20, Self.reply(24, ms: 24 * 215 * percent / 100, waits: 24 * 326))), "\(percent) %")
        }
        // ... and with some more: they cost a tenth of the time that was lost.
        #expect(!MemoryShortage.madeSlow(quick + Self.times(20, Self.reply(24, ms: 24 * 215 * 4, waits: 24 * 326 + 750))))
        // It rests nine tenths of the time behind another app: that is counted apart.
        #expect(!MemoryShortage.madeSlow(quick + Self.times(20, Self.reply(24, ms: 24 * 215, waits: 24 * 326, rested: 24 * 215 * 9))))
        // It waits for storage much oftener, and is hardly slower.
        #expect(!MemoryShortage.madeSlow(quick + Self.times(20, Self.reply(24, ms: 24 * 215 * 2, waits: 24 * 57_763))))
    }

    @Test("a few slow steps are no reason, nor is a task that is over before there is anything to compare")
    func tooFew() {
        let quick = Self.times(3, Self.quickOnPhone), slow = Self.shortOnPhone
        // One after a rest in which iOS used the memory for something else.
        #expect(!MemoryShortage.madeSlow(quick + [slow] + quick))
        #expect(!MemoryShortage.madeSlow(quick + [slow, slow]))
        // Three of a long task.
        #expect(!MemoryShortage.madeSlow(quick + Self.times(3, slow) + Self.times(4, Self.quickOnPhone)))
        #expect(!MemoryShortage.madeSlow([]) && !MemoryShortage.madeSlow([slow]))
        // A reply without a token or a time says nothing (and is no measure).
        let nothing = [Self.reply(0, ms: 0, waits: 0), Self.reply(0, ms: 90_000, waits: 90_000), Self.reply(24, ms: 0, waits: 0)]
        #expect(!MemoryShortage.madeSlow(nothing + nothing))
        #expect(MemoryShortage.madeSlow(nothing + quick + Self.times(3, slow)))
    }

    /// Recorded on the same computer with room for everything: Gemma 4 E2B on a single thread, while
    /// another program came to need the processor too.
    private static let slowComputer = [
        reply(18, ms: 4_850, waits: 0, prompt: 8_210), reply(18, ms: 5_270, waits: 0, prompt: 8_130),
        reply(18, ms: 5_390, waits: 0, prompt: 7_990), reply(18, ms: 6_140, waits: 0, prompt: 8_820),
        reply(18, ms: 5_750, waits: 0, prompt: 8_610), reply(23, ms: 7_830, waits: 0, prompt: 10_010),
        reply(18, ms: 6_050, waits: 0, prompt: 10_120), reply(18, ms: 6_210, waits: 0, prompt: 9_510),
    ]
}
