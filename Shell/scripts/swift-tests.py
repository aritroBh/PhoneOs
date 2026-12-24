#!/usr/bin/env python3
"""Runs the tests of the Swift package in groups, as many at a time as there are processors.

    python3 -I scripts/swift-tests.py [--group TESTS] [--jobs N] [--failed FILE]

Run `swift build --build-tests` first; the working directory is the package. `swift test` starts
every test at once. Most of them need the main thread, so each waits for all the others, and one
that waits for something with a time limit fails on a busy machine although nothing is wrong
(949 tests on four loaded processors: 71 failures; in groups of 40, four at a time: none, in the
same time).

Exit code 0: every test the package lists has run and passed. --failed names a file for the
suites of the groups that failed, one "JarvisKitTests.Suite" per line.
"""
import argparse
import concurrent.futures
import os
import platform
import re
import subprocess
import sys
import time

RAN = re.compile(r"Test run with (\d+) tests? .*?(passed|failed) after")


def out(*command):
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def suites():
    """{"JarvisKitTests.Suite": its tests}, and the tests that are in no suite."""
    found, alone = {}, []
    for line in out("swift", "test", "list", "--skip-build").splitlines():
        match = re.match(r"([A-Za-z_]\w*\.[A-Za-z_]\w*)([/.(])", line)
        if match and match.group(2) == "(":
            alone.append(line)
        elif match:
            found[match.group(1)] = found.get(match.group(1), 0) + 1
    return found, alone


def pack(found, size):
    """Groups of about `size` tests, the largest suites first."""
    groups = []
    for name, tests in sorted(found.items(), key=lambda item: (-item[1], item[0])):
        group = next((g for g in groups if g[0] + tests <= size), None)
        if group is None:
            group = [0, []]
            groups.append(group)
        group[0] += tests
        group[1].append(name)
    return groups


def program():
    """The test program itself, with nothing of SwiftPM around it, where there is one that runs by
    itself: Linux up to Swift 6.3. Swift 6.4 builds something else there, macOS a bundle."""
    if platform.system() != "Linux":
        return None
    folder = out("swift", "build", "--show-bin-path").strip()
    names = sorted(os.listdir(folder)) if os.path.isdir(folder) else []
    return next((os.path.join(folder, n) for n in names if n.endswith("PackageTests.xctest")), None)


def command(pattern, alone=False):
    if command.program:
        return [command.program, "--testing-library", "swift-testing", "--filter", pattern]
    return ["swift", "test", "--skip-build", *([] if alone else ["--ignore-lock"]), "--filter", pattern]


command.program = None


def run(pattern, alone=False):
    began = time.monotonic()
    done = subprocess.run(command(pattern, alone), stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, errors="replace")
    said = re.sub(r"\x1b\[[0-9;]*m", "", done.stdout)  # colours
    return done.returncode, sum(int(n) for n, _ in RAN.findall(said)), said, time.monotonic() - began


def unfinished(text):
    began = re.findall(r"◇ Test (.*) started\.", text)
    ended = set(re.findall(r"[✔✘] Test (.*?) (?:passed|failed) after", text))
    return ["did not end: " + name for name in began if name not in ended]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--group", type=int, default=40)
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 2)
    parser.add_argument("--failed")
    options = parser.parse_args()

    found, alone = suites()
    wanted = sum(found.values()) + len(alone)
    if not wanted:
        sys.exit("swift-tests: the package lists no tests; run `swift build --build-tests` first")
    work = [(names, "^(" + "|".join(re.escape(n) for n in names) + ")[/.]") for _, names in pack(found, options.group)]
    if alone:
        work.append(([], "^(" + "|".join(re.escape(t) for t in alone) + ")"))
    print(f"swift-tests: {wanted} tests, {len(work)} groups, {options.jobs} at a time", flush=True)

    began, total, failed = time.monotonic(), 0, []
    command.program = program()
    with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
        results = {pool.submit(run, pattern): (names, pattern) for names, pattern in work}
        for future in concurrent.futures.as_completed(results):
            names, pattern = results[future]
            code, ran, text, seconds = future.result()
            if code and not ran:  # it never got to the tests: once more, with nothing beside it
                again = run(pattern, alone=True)
                text += "\n--- once more, alone ---\n" + again[2]
                code, ran, seconds = again[0], again[1], seconds + again[3]
            total += ran
            print(f"{'FAILED' if code else 'ok    '} {ran:4} tests {seconds:6.1f} s  "
                  + ", ".join(n.split(".", 1)[1] for n in names)[:110], flush=True)
            if code:
                failed.append((names, text))

    for names, text in failed:
        print("::group::a group that failed: " + ", ".join(names)[:150])
        print(text)
        print("::endgroup::")
    if failed:
        print("\nWhat failed:")
        for _, text in failed:
            wrong = [line.strip()[:500] for line in text.splitlines()
                     if re.search(r"✘ Test .* recorded an issue|^error:|Fatal error|unexpected signal", line)]
            # A crash says nothing: the tests that had started and not ended.
            print("\n".join(wrong[:60] or unfinished(text) or text.splitlines()[-15:]))
        if options.failed:
            with open(options.failed, "w", encoding="utf-8") as file:
                file.writelines(n + "\n" for names, _ in failed for n in names)
    elif total != wanted:
        print(f"swift-tests: {wanted - total} of the {wanted} tests did not run")
    print(f"swift-tests: {total} tests in {time.monotonic() - began:.0f} s, "
          + (f"{len(failed)} groups failed" if failed else "passed" if total == wanted else "not all"))
    sys.exit(1 if failed or total != wanted else 0)


if __name__ == "__main__":
    main()
