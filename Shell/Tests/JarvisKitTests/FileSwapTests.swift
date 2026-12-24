import Foundation
import Testing
@testable import JarvisKit

@Suite("Several files as one (FileSwap)", .timeLimit(.minutes(1)))
struct FileSwapTests {
    private static let names = ["history.json", "memory.json", "settings.json", "skills.json", "workflows.json"]

    private func contents(_ what: String) -> [String: Data] {
        Dictionary(uniqueKeysWithValues: Self.names.map { ($0, Data("\(what) \($0)".utf8)) })
    }

    /// A folder whose files say "old", one of them missing: a store that was never saved.
    private func folder() throws -> JarvisPaths {
        let paths = JarvisPaths(directory: scratchDirectory("swap"))
        try FileManager.default.createDirectory(at: paths.directory, withIntermediateDirectories: true)
        for (name, data) in contents("old") where name != "workflows.json" {
            try data.write(to: paths.directory.appendingPathComponent(name))
        }
        return paths
    }

    private func state(_ paths: JarvisPaths) -> [String: String] {
        let all = (try? FileManager.default.contentsOfDirectory(atPath: paths.directory.path)) ?? []
        return Dictionary(uniqueKeysWithValues: all.map { name in
            (name, (try? String(contentsOf: paths.directory.appendingPathComponent(name), encoding: .utf8)) ?? "a folder")
        })
    }

    @Test("ended at every step by every fault: a launch finds all of the old files or all of the new ones, and nothing else")
    func everyStep() throws {
        let clean = try folder()
        defer { try? FileManager.default.removeItem(at: clean.directory) }
        let old = state(clean)
        let counting = FaultyFiles()
        try FileSwap.replace(contents("new"), in: clean, files: counting)
        let new = state(clean)
        #expect(Set(new.keys) == Set(Self.names) && new.values.allSatisfy { $0.hasPrefix("new") })
        let calls = counting.calls
        #expect(calls.count > 20, "\(calls)")

        var kept = 0, replaced = 0
        for fault in FaultyFiles.Fault.allCases {
            for step in 0..<calls.count {
                let at = "\(fault) at \(calls[step])"
                let paths = try folder()
                defer { try? FileManager.default.removeItem(at: paths.directory) }
                let files = FaultyFiles(fault, at: step)
                var error: (any Error)?
                do { try FileSwap.replace(contents("new"), in: paths, files: files) } catch let e { error = e }

                // The next launch.
                paths.removeLeftovers()
                let after = state(paths)
                #expect(after == old || after == new, "\(at): \(after)")
                if after == old { kept += 1 } else { replaced += 1 }
                if !files.isDead {
                    if error == nil {
                        #expect(after == new, "\(at): said to be done")
                    } else {
                        #expect(after == old || error is FileSwap.Unfinished, "\(at): said to have changed nothing")
                    }
                }
                // And the next restore works.
                try FileSwap.replace(contents("newer"), in: paths)
                #expect(state(paths).values.allSatisfy { $0.hasPrefix("newer") }, "\(at)")
            }
        }
        // Both ends were seen: the marker is what decides.
        #expect(kept > 20 && replaced > 20, "\(kept) old, \(replaced) new")
    }

    @Test("a power cut that loses only some of the renames cannot mix old and new")
    func partOfTheRenames() throws {
        // The order that rules it out: the marker is on the disk before the first file is
        // replaced, and every replaced file before the marker goes.
        let paths = try folder()
        defer { try? FileManager.default.removeItem(at: paths.directory) }
        let files = FaultyFiles()
        try FileSwap.replace(contents("new"), in: paths, files: files)
        let calls = files.calls
        let marked = try #require(calls.firstIndex(of: .rename(".ready", to: "ready")))
        let first = try #require(calls.firstIndex { if case .rename(let from, _) = $0 { from == "history.json" } else { false } })
        let last = try #require(calls.lastIndex { if case .rename = $0 { true } else { false } })
        let gone = try #require(calls.firstIndex(of: .remove("ready")))
        let folder = paths.directory.lastPathComponent
        #expect(calls[marked..<first].contains(.sync("restore")), "\(calls)")
        #expect(calls[last..<gone].contains(.sync(folder)), "\(calls)")
        #expect(calls[..<marked].contains(.sync("restore")) && calls[..<marked].contains(.sync(folder)), "\(calls)")
    }

    @Test("finishing reads no file: it works before the first unlock after a restart")
    func finishingReadsNothing() throws {
        let paths = try folder()
        defer { try? FileManager.default.removeItem(at: paths.directory) }
        // Cut off right after the marker counts.
        let files = FaultyFiles { _, call in if case .rename("history.json", _) = call { .kill } else { nil } }
        #expect(throws: (any Error).self) { try FileSwap.replace(contents("new"), in: paths, files: files) }
        #expect(FileSwap.isUnfinished(in: paths))
        let launch = FaultyFiles { _, call in if case .read = call { .ioError } else { nil } }
        try FileSwap.finish(in: paths, files: launch)
        #expect(!launch.calls.contains { if case .read = $0 { true } else { false } })
        #expect(state(paths).values.allSatisfy { $0.hasPrefix("new") })
        #expect(!FileSwap.isUnfinished(in: paths))
    }

    @Test("only Jarvis's own files are put in place, whatever lies in the folder")
    func strangeNames() throws {
        let paths = try folder()
        defer { try? FileManager.default.removeItem(at: paths.directory) }
        let folder = paths.directory.appendingPathComponent("restore")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        for name in ["ready", "skills.json", "remote-audit.json", "workflow-schedule.json", "x.json"] {
            try Data("new \(name)".utf8).write(to: folder.appendingPathComponent(name))
        }
        try FileSwap.finish(in: paths)
        #expect(state(paths)["skills.json"] == "new skills.json")
        #expect(Set(state(paths).keys) == ["history.json", "memory.json", "settings.json", "skills.json"])
    }
}
