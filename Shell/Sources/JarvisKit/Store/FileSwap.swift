import Foundation

/// Replaces several of Jarvis's files as one change (a restored backup): a kill, a power cut
/// or an error at any point leaves all of the old files or all of the new ones.
///
/// 1. The new files are written to a folder of their own (`restore/`) and synced. Only this
///    needs room on the disk.
/// 2. A file named `ready` appears beside them. From then on the change counts and is brought
///    to its end, by this process or by the next launch. Before that a launch throws the
///    folder away.
/// 3. Each file is renamed over the one it replaces, and the folder goes.
///
/// Bringing it to its end needs only the names of the files, never their contents, so it works
/// at a launch before the first unlock too, when nothing can be read. It happens before
/// anything reads a store (`JarvisPaths.removeLeftovers`).
enum FileSwap {
    /// The files a swap may replace. The names in the folder are compared with these, so
    /// nothing else in it is ever put in place.
    static func names(of paths: JarvisPaths) -> Set<String> {
        Set([paths.settings, paths.skills, paths.workflows, paths.memory, paths.demoMemory, paths.history].map(\.lastPathComponent))
    }

    /// Puts `contents` (by file name) in place of the files in the directory of `paths`.
    /// Throws when nothing changed, or `Unfinished` when it counts and could not be finished.
    static func replace(_ contents: [String: Data], in paths: JarvisPaths, files: any FileLayer = DiskFiles()) throws {
        // What an earlier swap left: done or thrown away before this one starts.
        try finish(in: paths, files: files)
        let folder = folder(in: paths)
        let ready = folder.appendingPathComponent(marker)
        do {
            try files.createDirectory(folder)
            for (name, data) in contents.sorted(by: { $0.key < $1.key }) {
                precondition(names(of: paths).contains(name))
                let file = folder.appendingPathComponent(name)
                try files.write(data, to: file)
                try files.sync(file)
            }
            let preparing = folder.appendingPathComponent("." + marker)
            try files.write(Data(), to: preparing)
            try files.sync(preparing)
            // The files' names and the folder's own have to be on the disk before the marker
            // counts.
            try files.sync(folder)
            try files.sync(paths.directory)
            try files.rename(preparing, to: ready)
        } catch {
            try? files.remove(folder)
            throw error
        }
        do {
            // Before the first file is replaced: a power cut must not lose the marker and
            // keep the replaced file.
            try files.sync(folder)
        } catch {
            // Taken back, unless even that fails: then it counts, and goes on to its end.
            if (try? files.remove(ready)) != nil {
                try? files.remove(folder)
                throw error
            }
        }
        do {
            try finish(in: paths, files: files)
        } catch {
            // A rename needs no room and nothing else uses the folder: once more, then it is
            // left to the next launch.
            do { try finish(in: paths, files: files) } catch { throw Unfinished(reason: StoredFile.describe(error)) }
        }
    }

    /// The change counts, and some of its files are not in place yet.
    struct Unfinished: Error, Equatable {
        var reason: String
    }

    /// Brings a swap that counts to its end and throws away one that does not. For the launch,
    /// before anything reads or saves. Nothing to do is no error.
    static func finish(in paths: JarvisPaths, files: any FileLayer = DiskFiles()) throws {
        let folder = folder(in: paths)
        guard files.exists(folder) else { return }
        let ready = folder.appendingPathComponent(marker)
        if files.exists(ready) {
            for name in try files.names(in: folder).sorted() where names(of: paths).contains(name) {
                try files.rename(folder.appendingPathComponent(name), to: paths.directory.appendingPathComponent(name))
            }
            // The renames have to survive a power cut before the marker goes.
            try files.sync(paths.directory)
            try files.remove(ready)
        }
        try files.remove(folder)
    }

    /// Whether a swap that counts is still waiting for its end.
    static func isUnfinished(in paths: JarvisPaths, files: any FileLayer = DiskFiles()) -> Bool {
        files.exists(folder(in: paths).appendingPathComponent(marker))
    }

    private static let marker = "ready"

    private static func folder(in paths: JarvisPaths) -> URL {
        paths.directory.appendingPathComponent("restore", isDirectory: true)
    }
}
