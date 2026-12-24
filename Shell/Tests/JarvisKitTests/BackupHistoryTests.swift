import Foundation
import JarvisCore
import Testing
@testable import JarvisKit

@Suite("Backup: past tasks", .timeLimit(.minutes(1)))
struct BackupHistoryTests {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)

    private func record(_ id: String, at seconds: Double = 1_700_000_000, task: String = "open Notes") -> TaskRecord {
        TaskRecord(id: id, task: task, status: .success, summary: "Done", steps: 3, modelCalls: 2, durationMs: 4_000,
                   apps: ["com.apple.mobilenotes"], finishedAt: Date(timeIntervalSince1970: seconds))
    }

    private func read(_ json: String) -> BackupHistory? { BackupHistory(json: json, now: now) }

    @Test("what goes in comes out, marked as coming from a backup")
    func roundTrip() throws {
        var run = record("9f1c0b8e-0000-4000-8000-00000000000a", at: 1_700_000_900, task: "Morgens 🌻 «привет»")
        run.isWorkflow = true
        run.workflowRunId = run.id
        run.workflowName = "Morning"
        run.sessionIds = ["s-1", "s-2"]
        run.requestedBy = "Ana's Mac"
        let records = [run, record("s-1", at: 1_700_000_800), record("s-2", at: 1_700_000_700)]
        let back = try #require(read(try BackupHistory.json(records)))
        #expect(back.refused == 0)
        #expect(back.records == records.map { var r = $0; r.fromBackup = true; return r })
    }

    @Test("passwords, codes and card numbers do not go into the file")
    func noSecrets() throws {
        var secret = record("a", task: "log in with password: Tr0ub4dor&3 and code 471193")
        secret.summary = "Paid with 4111 1111 1111 1111"
        let json = try BackupHistory.json([secret])
        for text in ["Tr0ub4dor", "471193", "4111"] { #expect(!json.contains(text), "\(text)") }
        #expect(json.contains("log in with"))
    }

    @Test("an entry somebody else made is cleaned or left out; the good ones beside it stay")
    func hostile() throws {
        let good = try BackupHistory.json([record("good")]).dropFirst(#"{"records":["#.count).dropLast(2)
        func with(_ key: String, _ value: String) -> String {
            var object = try! JSONSerialization.jsonObject(with: Data(good.utf8)) as! [String: Any]
            object["id"] = "other"
            object[key] = try! JSONSerialization.jsonObject(with: Data(value.utf8), options: .fragmentsAllowed)
            return String(decoding: try! JSONSerialization.data(withJSONObject: object), as: UTF8.self)
        }
        let refused = [
            with("id", #""../../settings""#), with("id", #""""#), with("id", "7"), with("status", #""approved""#),
            with("finishedAt", #""2099-01-01T00:00:00Z""#), with("finishedAt", #""1960-01-01T00:00:00Z""#), with("finishedAt", "5"),
            with("sessionIds", #"["a/b"]"#), with("workflowRunId", #""x y""#), with("steps", "1e40"),
            with("apps", "[" + Array(repeating: #""a""#, count: 51).joined(separator: ",") + "]"), "7", "null", "[]", "{}",
        ]
        for entry in refused {
            let history = try #require(read(#"{"records":[\#(entry),\#(good)]}"#), "\(entry)")
            #expect(history.records.map(\.id) == ["good"] && history.refused == 1, "\(entry)")
        }
        let twice = try #require(read(#"{"records":[\#(good),\#(good)]}"#))
        #expect(twice.records.count == 1 && twice.refused == 1)

        let loud = try #require(read(#"{"records":[\#(with("task", #""a\u202Eb\u0000\n\nc\u200B  d""#))]}"#)?.records.first)
        #expect(loud.task == "ab c d" && loud.fromBackup == true)
        let long = try #require(read(#"{"records":[\#(with("summary", "\"" + String(repeating: "x", count: 9_000) + "\""))]}"#)?.records.first)
        #expect(long.summary.count == 2_000)
        let numbers = try #require(read(#"{"records":[\#(with("durationMs", "-9223372036854775808"))]}"#)?.records.first)
        #expect(numbers.durationMs == 0)
        let apps = try #require(read(#"{"records":[\#(with("apps", #"["com.x","not an id",""]"#))]}"#)?.records.first)
        #expect(apps.apps == ["com.x"])
        // It cannot take the mark away.
        let own = try #require(read(#"{"records":[\#(with("fromBackup", "false"))]}"#)?.records.first)
        #expect(own.fromBackup == true)
        for none in ["", "[]", "{}", #"{"records":7}"#] { #expect(read(none) == nil, "\(none)") }
    }

    @Test("the phone's own entries stay as they are, and go first when there is no room")
    func merging() throws {
        let own = (0..<6).map { record("own-\($0)", at: 1_700_000_000 - Double($0) * 100) }
        // Between, before and after the phone's, and one the phone has in another version.
        var file = (0..<6).map { record("file-\($0)", at: 1_700_000_050 - Double($0) * 100) }
        file.append(record("own-3", at: 1_600_000_000, task: "something else"))
        let history = BackupHistory(records: file.sorted { $0.finishedAt > $1.finishedAt })

        let all = history.merged(into: own, capacity: 200)
        #expect(all.records.map(\.id) == (0..<6).flatMap { ["file-\($0)", "own-\($0)"] })
        #expect((all.added, all.here, all.noRoom) == (6, 1, 0))
        #expect(all.records.filter { $0.id.hasPrefix("own") } == own)

        let some = history.merged(into: own, capacity: 8)
        #expect(some.records.map(\.id) == ["file-0", "own-0", "file-1", "own-1", "own-2", "own-3", "own-4", "own-5"])
        #expect((some.added, some.noRoom) == (2, 4))
        #expect(history.merged(into: own, capacity: 3).records == own)
        #expect(history.merged(into: [], capacity: 200).records.count == 7)
        // The same file again adds nothing.
        #expect(history.merged(into: all.records, capacity: 200).records == all.records)
    }

    @Test("a history written before entries could come from a backup still loads")
    func olderHistory() throws {
        let dir = scratchDirectory("older-history")
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let url = dir.appendingPathComponent("history.json")
        try Data(#"[{"apps":[],"durationMs":1,"finishedAt":"2026-01-01T00:00:00Z","id":"a","modelCalls":0,"status":"success","steps":1,"summary":"s","task":"t"}]"#.utf8).write(to: url)
        let read = TaskHistoryStore(fileURL: url).read()
        #expect(read.value(or: []).first?.fromBackup == nil && read.value(or: []).count == 1)
    }
}
