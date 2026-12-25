#!/usr/bin/env python3
"""Runs the tests of the Swift package under the thread or the address sanitizer (Linux).

    python3 -I scripts/sanitize.py thread|address [--jobs N] [--only TEXT]

Run scripts/bootstrap.sh first. The tests run in small groups. Only what the sanitizer reports
counts: it makes them ten times slower, so some miss their time limits, which is no fault here
(they are listed). Exit code 0: every test ran and the sanitizer reported nothing.

The thread sanitizer cannot see Swift's `Mutex` change hands: on Linux the path a waiting
thread takes is in a compiled library. It would call every hand-over a race. So it is given a
copy of the package (.build/sanitize-thread/tree) in which `Mutex` is a mutex of pthreads.
"""
import argparse
import collections
import concurrent.futures
import glob
import os
import re
import shutil
import subprocess
import sys

SHELL = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REPOSITORY = os.path.dirname(SHELL)
# Small groups: a group that crashes or hangs hides little.
GROUP = 15
# A group that takes longer than this many seconds hangs.
LONGEST = 1800

# On one line, so that a report names the right one.
IMPORTS = "import VisibleMutex; import struct Synchronization.Atomic"
MUTEX = """// Written by scripts/sanitize.py: `Synchronization.Mutex` on a mutex the sanitizer knows.
import Glibc

public struct Mutex<Value: ~Copyable>: ~Copyable, @unchecked Sendable {
    private let lock: UnsafeMutablePointer<pthread_mutex_t>
    private let value: UnsafeMutablePointer<Value>

    public init(_ initial: consuming sending Value) {
        lock = .allocate(capacity: 1)
        pthread_mutex_init(lock, nil)
        value = .allocate(capacity: 1)
        value.initialize(to: initial)
    }

    deinit {
        value.deinitialize(count: 1)
        value.deallocate()
        pthread_mutex_destroy(lock)
        lock.deallocate()
    }

    public borrowing func withLock<Result: ~Copyable, E: Error>(
        _ body: (inout sending Value) throws(E) -> sending Result
    ) throws(E) -> sending Result {
        pthread_mutex_lock(lock)
        defer { pthread_mutex_unlock(lock) }
        return try body(&value.pointee)
    }

    public borrowing func withLockIfAvailable<Result: ~Copyable, E: Error>(
        _ body: (inout sending Value) throws(E) -> sending Result
    ) throws(E) -> sending Result? {
        guard pthread_mutex_trylock(lock) == 0 else { return nil }
        defer { pthread_mutex_unlock(lock) }
        return try body(&value.pointee)
    }
}
"""


def write(path, text):
    """Writes a file unless it holds this text already: a new date means a new build."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    if os.path.exists(path):
        with open(path, encoding="utf-8") as file:
            if file.read() == text:
                return
    with open(path, "w", encoding="utf-8") as file:
        file.write(text)


def copy_with_visible_mutex(tree):
    """The package beside links to the rest of the repository (tests read files of it)."""
    os.makedirs(tree, exist_ok=True)
    for name in os.listdir(REPOSITORY):
        link = os.path.join(tree, name)
        if name not in ("Shell", ".git") and not os.path.lexists(link):
            os.symlink(os.path.join(REPOSITORY, name), link)
    package = os.path.join(tree, "Shell")
    wanted = set()
    for top in ("Sources", "Tests"):
        for folder, _, names in os.walk(os.path.join(SHELL, top)):
            for name in names:
                source = os.path.join(folder, name)
                target = os.path.join(package, os.path.relpath(source, SHELL))
                wanted.add(target)
                if name.endswith(".swift"):
                    with open(source, encoding="utf-8") as file:
                        text = file.read()
                    write(target, re.sub(r"(?m)^import Synchronization$", IMPORTS, text))
                elif not os.path.exists(target) or os.path.getmtime(target) < os.path.getmtime(source):
                    os.makedirs(os.path.dirname(target), exist_ok=True)
                    shutil.copy2(source, target)
    mutex = os.path.join(package, "Sources", "VisibleMutex", "Mutex.swift")
    write(mutex, MUTEX)
    wanted.add(mutex)
    for top in ("Sources", "Tests"):  # files that are gone from the package
        for folder, _, names in os.walk(os.path.join(package, top)):
            for name in names:
                if os.path.join(folder, name) not in wanted:
                    os.remove(os.path.join(folder, name))
    with open(os.path.join(SHELL, "Package.swift"), encoding="utf-8") as file:
        manifest = file.read()
    for old, new in (
        ('dependencies: ["JarvisCore"],', 'dependencies: ["JarvisCore", "VisibleMutex"],'),
        ('dependencies: ["JarvisKit", "JarvisCore"],', 'dependencies: ["JarvisKit", "JarvisCore", "VisibleMutex"],'),
        ("\nlet package = Package(", '\ntargets.append(.target(name: "VisibleMutex", path: "Sources/VisibleMutex"))\n\nlet package = Package('),
    ):
        if manifest.count(old) != 1:
            sys.exit(f"sanitize: Package.swift has changed; {old!r} is not there once")
        manifest = manifest.replace(old, new)
    write(os.path.join(package, "Package.swift"), manifest)
    for name in os.listdir(SHELL):
        link = os.path.join(package, name)
        if name not in ("Sources", "Tests", "Package.swift", ".build") and not os.path.lexists(link):
            os.symlink(os.path.join(SHELL, name), link)
    return package


def groups(listing, only):
    found = collections.Counter()
    for line in listing.splitlines():
        match = re.match(r"([A-Za-z_]\w*\.[A-Za-z_]\w*)[/.]", line)
        if match and only in match.group(1):
            found[match.group(1)] += 1
    packed = []
    for name, tests in sorted(found.items(), key=lambda item: (-item[1], item[0])):
        group = next((g for g in packed if g[0] + tests <= GROUP), None)
        if group is None:
            group = [0, []]
            packed.append(group)
        group[0] += tests
        group[1].append(name)
    return packed


def run(program, names, log, environment):
    pattern = "^(" + "|".join(re.escape(n) for n in names) + ")[/.]"
    command = [program, "--testing-library", "swift-testing", "--filter", pattern]
    try:
        done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                              errors="replace", timeout=LONGEST, env={**os.environ, **environment(log)})
        said, code = done.stdout, done.returncode
    except subprocess.TimeoutExpired:
        said, code = "", "hangs"
    said = re.sub(r"\x1b\[[0-9;]*m", "", said)
    ran = sum(int(n) for n in re.findall(r"Test run with (\d+) tests?", said))
    return names, code, ran, said


def reports(folder):
    """The different things that were reported, each with one full report."""
    found = {}
    for path in sorted(glob.glob(os.path.join(folder, "report-*"))):
        with open(path, errors="replace", encoding="utf-8") as file:
            for report in re.split(r"(?m)^=+\n", file.read()):
                summary = re.search(r"SUMMARY: \w+: (.*)", report)
                if summary:
                    what = re.sub(r"\s*\((?:[^()]*\+0x|BuildId:)[^)]*\)", "", summary.group(1))
                    count, first = found.get(what, (0, report))
                    found[what] = (count + 1, first)
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("kind", choices=["thread", "address"])
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 2)
    parser.add_argument("--only", default="", help="suites whose name holds this text")
    options = parser.parse_args()

    base = os.path.join(SHELL, ".build", f"sanitize-{options.kind}")
    package = copy_with_visible_mutex(os.path.join(base, "tree")) if options.kind == "thread" else SHELL
    build = ["--package-path", package, "--scratch-path", os.path.join(base, "build"), f"--sanitize={options.kind}"]
    if subprocess.run(["swift", "build", "--build-tests", *build]).returncode:
        sys.exit("sanitize: it does not build")
    listing = subprocess.run(["swift", "test", "list", "--skip-build", *build], check=True, capture_output=True, text=True)
    folder = subprocess.run(["swift", "build", "--show-bin-path", *build], check=True, capture_output=True, text=True)
    folder = folder.stdout.strip()
    program = next(os.path.join(folder, n) for n in sorted(os.listdir(folder)) if n.endswith("PackageTests.xctest"))

    logs = os.path.join(base, "reports")
    shutil.rmtree(logs, ignore_errors=True)
    os.makedirs(logs)
    if options.kind == "thread":
        def environment(log):
            return {"TSAN_OPTIONS": f"halt_on_error=0 exitcode=0 history_size=4 log_path={log}"}
    else:
        # Leaks are left out: Foundation keeps much to the end on purpose.
        def environment(log):
            return {"ASAN_OPTIONS": f"detect_leaks=0 log_path={log}"}

    work = groups(listing.stdout, options.only)
    wanted, total, late, broken = sum(g[0] for g in work), 0, [], []
    with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
        jobs = [pool.submit(run, program, names, os.path.join(logs, f"report-{i}"), environment)
                for i, (_, names) in enumerate(work)]
        for job in concurrent.futures.as_completed(jobs):
            names, code, ran, said = job.result()
            total += ran
            late += re.findall(r"✘ (Test .*? recorded an issue.*)", said)
            if not ran:
                broken.append(f"exit {code}: {', '.join(names)}\n" + "\n".join(said.splitlines()[-15:]))

    found = reports(logs)
    for what, (count, first) in sorted(found.items(), key=lambda item: -item[1][0]):
        print(f"\n{count} times: {what}\n{first}")
    for text in broken:
        print("\nended early:", text)
    if late:
        print(f"\nTests that failed at this speed ({len(late)}):")
        print("\n".join(line[:300] for line in late))
    print(f"\nsanitize {options.kind}: {total} of {wanted} tests ran, {len(found)} different reports in {logs}")
    sys.exit(1 if found or broken or total != wanted else 0)


if __name__ == "__main__":
    main()
