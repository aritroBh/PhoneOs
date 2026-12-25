import Foundation
import JarvisCore

/// Codable mirror of the core's `LocalModelTemplate`: how a model wants its conversation
/// written.
public enum LocalChatTemplate: String, Sendable, Equatable, Codable, CaseIterable {
    /// Recognised from the model file.
    case fromFile = "from_file"
    /// The Qwen 3 instruct models.
    case chatML = "chatml"
    /// The same with an empty thought already closed, so that a model that would think aloud
    /// first answers at once (Qwen 3.5).
    case chatMLNoThinking = "chatml_no_thinking"
    case gemma
    case llama3
    case gemma4

    public var core: LocalModelTemplate {
        switch self {
        case .fromFile: .fromFile
        case .chatML: .chatMl
        case .chatMLNoThinking: .chatMlNoThink
        case .gemma: .gemma
        case .llama3: .llama3
        case .gemma4: .gemma4
        }
    }

    /// A name this build does not know (a file written by a newer Jarvis) reads as the
    /// file's own template.
    public init(from decoder: any Decoder) throws {
        self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .fromFile
    }
}

/// A model that can run on the phone: what it is, where its file comes from and how the
/// file is recognised.
public struct LocalModelEntry: Sendable, Equatable, Codable, Identifiable {
    /// Also the file's name on disk (`ModelFiles.isPlainName`). A different file gets a
    /// different id: an installed model keeps its own record.
    public let id: String
    public let name: String
    /// One honest line for the owner: what was seen in the evaluation, not a promise.
    public let note: String
    /// Where the file is, pinned to one commit; `nil` for a file the owner brought.
    public let url: URL?
    public let bytes: Int64
    /// 64 lower-case hex digits.
    public let sha256: String
    /// `nil` when Jarvis does not know it (a file the owner brought).
    public let licence: String?
    public let licenceURL: URL?
    public let template: LocalChatTemplate
    /// Tokens of prompt and reply together that the core plans with. The model is opened
    /// with more room than that (`windowTokens`).
    public let contextTokens: UInt32
    /// Memory iOS counts for the loaded model: what it keeps of the prompt at `windowTokens`
    /// and its working buffers. Not the file: the engine maps it, and pages that are only
    /// mapped are not counted (docs/research/iphone/memory.md). A model for which iOS leaves
    /// too little (`ModelMemory`) is not offered, so the number has to fit the engine that is
    /// built in.
    public var memoryBytes: Int64

    public init(id: String, name: String, note: String, url: URL?, bytes: Int64, sha256: String, licence: String?,
                licenceURL: URL?, template: LocalChatTemplate, contextTokens: UInt32, memoryBytes: Int64) {
        self.id = id
        self.name = name
        self.note = note
        self.url = url
        self.bytes = bytes
        self.sha256 = sha256
        self.licence = licence
        self.licenceURL = licenceURL
        self.template = template
        self.contextTokens = contextTokens
        self.memoryBytes = memoryBytes
    }

    /// The window the model is opened with. The core estimates the tokens of a prompt
    /// (`jarvis_observe::estimate_tokens`). Counted with the models' own tokenizers on every
    /// prompt of the simulator's 93 tasks a text takes at most 1.09 times its estimate, and
    /// the system prompt 0.82 times. An eighth more than the core plans with holds that and
    /// the template's marks: 4,608 for 4,096. (6,400 until 2026-12-24, while the core counted a
    /// token for every 4 bytes, which was up to 1.63 times too few.)
    public var windowTokens: UInt32 { contextTokens / 8 * 9 }

    /// How the engine opens it for a task.
    var engineOptions: LocalModelOptions {
        LocalModelOptions(contextTokens: windowTokens, threads: 0 /* the engine chooses for the phone */, template: template.core)
    }
}

/// The models Jarvis offers, in the order the screen shows them. This is the one place to
/// change them; `LocalModelCatalogTests` checks the shape of every entry.
///
/// How the values were found:
/// - `bytes` and `sha256`: from the file downloaded once at the pinned commit.
/// - the notes: `docs/MODEL-EVAL.md`. Gemma 4 E2B was measured there too and finished no
///   task, so it is not offered.
/// - `contextTokens`: 4,096, the window of every run of that evaluation (its largest prompt
///   was 864 tokens).
/// - `memoryBytes`: what the engine says for a window of 6,400 tokens (`memoryNeed`; the first
///   line of `cargo run --release --features llama --example measure -- FILE --context 6400` in
///   core/jarvis-llm), rounded up. It was asked on a Linux computer in a build like the
///   phone's: with a matrix library, prompts are read in pieces of 512 tokens (128 without
///   one), and that takes more room. The window is 4,608 now, so this is the most it can
///   need. Not measured on a phone.
public enum LocalModelCatalog {
    public static let standard: [LocalModelEntry] = [
        LocalModelEntry(
            id: "qwen3.5-4b-q4_k_m",
            name: "Qwen3.5 4B",
            note: "The most capable of the models tried so far: 14 of the 17 test tasks it finished were right.",
            url: huggingFace("unsloth/Qwen3.5-4B-GGUF", commit: "e87f176479d0855a907a41277aca2f8ee7a09523",
                             file: "Qwen3.5-4B-Q4_K_M.gguf"),
            bytes: 2_740_937_888,
            sha256: "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
            licence: "Apache 2.0",
            licenceURL: URL(string: "https://huggingface.co/Qwen/Qwen3.5-4B/blob/main/LICENSE"),
            template: .chatMLNoThinking,
            contextTokens: 4_096,
            // 660 MiB: 300 for the prompt and the state after the system prompt, 360 to work in.
            memoryBytes: 700_000_000
        ),
        LocalModelEntry(
            id: "qwen3-4b-instruct-2507-q4_k_m",
            name: "Qwen3 4B",
            note: "Simpler and older. About a third of the test tasks were right.",
            url: huggingFace("unsloth/Qwen3-4B-Instruct-2507-GGUF", commit: "a06e946bb6b655725eafa393f4a9745d460374c9",
                             file: "Qwen3-4B-Instruct-2507-Q4_K_M.gguf"),
            bytes: 2_497_281_120,
            sha256: "3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597",
            licence: "Apache 2.0",
            licenceURL: URL(string: "https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507/blob/main/LICENSE"),
            template: .chatML,
            contextTokens: 4_096,
            // 1,232 MiB: 900 for the prompt, 332 to work in.
            memoryBytes: 1_300_000_000
        ),
    ]

    /// The address of one file of a repository at one commit: the bytes behind it never
    /// change (a branch name instead of the commit would follow every upload).
    static func huggingFace(_ repository: String, commit: String, file: String) -> URL? {
        URL(string: "https://huggingface.co/\(repository)/resolve/\(commit)/\(file)")
    }
}

/// Sizes in the owner's words, in the decimal units iPhone Settings uses.
public enum ModelSize {
    public static func words(_ bytes: Int64) -> String {
        let bytes = max(bytes, 0)
        guard bytes >= 1_000_000_000 else { return "\((bytes + 500_000) / 1_000_000) MB" }
        let tenths = (bytes + 50_000_000) / 100_000_000
        return "\(tenths / 10).\(tenths % 10) GB"
    }
}
