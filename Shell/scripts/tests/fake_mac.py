#!/usr/bin/env python3
"""Stands in for the Mac tools install-on-iphone.sh calls, under each of their names (the test
puts links to this file first in PATH). It writes down every call and answers from
scenario.json, both in the folder $FAKE_MAC. The JSON has the shape `devicectl` writes."""
import datetime
import json
import os
import plistlib
import shutil
import sys

ROOT = os.environ["FAKE_MAC"]
tool, args = os.path.basename(sys.argv[0]), sys.argv[1:]
with open(os.path.join(ROOT, "scenario.json"), encoding="utf-8") as f:
    scenario = json.load(f)
with open(os.path.join(ROOT, "calls.jsonl"), "a", encoding="utf-8") as f:
    f.write(json.dumps([tool] + args) + "\n")
said = " ".join([tool] + args)

for part, text in scenario.get("fail", {}).items():
    if part in said:
        print(text)
        sys.exit(1)
# Fails so many times, then no longer.
for part, (times, text) in scenario.get("fail_first", {}).items():
    with open(os.path.join(ROOT, "calls.jsonl"), encoding="utf-8") as f:
        so_far = sum(part in " ".join(json.loads(line)) for line in f)
    if part in said and so_far <= times:
        print(text)
        sys.exit(1)
# Builds that do not say this fail.
for part, text in scenario.get("build_needs", {}).items():
    if tool == "xcodebuild" and "-derivedDataPath" in args and part not in said:
        print(text)
        sys.exit(1)


def option(name):
    return args[args.index(name) + 1] if name in args else None


def answer(result):
    with open(option("--json-output"), "w", encoding="utf-8") as f:
        json.dump({"info": {"outcome": "success"}, "result": result}, f)


def package(path, days, frameworks=()):
    os.makedirs(path, exist_ok=True)
    ends = datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None) + datetime.timedelta(days=days)
    with open(os.path.join(path, "embedded.mobileprovision"), "wb") as f:
        f.write(b"\x30\x82signed" + plistlib.dumps({"ExpirationDate": ends, "TeamIdentifier": ["A1B2C3D4E5"]}) + b"\x00end")
    for name in frameworks:
        os.makedirs(os.path.join(path, "Frameworks", name), exist_ok=True)


if tool == "uname":
    print("Darwin")
elif tool == "xcodebuild":
    if args == ["-version"]:
        if not scenario.get("xcode", "27.2"):
            sys.exit(1)
        print("Xcode %s\nBuild version 27C100" % scenario.get("xcode", "27.2"))
    elif option("-derivedDataPath"):
        products = os.path.join(option("-derivedDataPath"), "Build", "Products")
        if args[-1] == "build":
            package(os.path.join(products, "Release-iphoneos", "Jarvis.app"), scenario.get("days", 6.99))
        elif args[-1] == "build-for-testing":
            package(os.path.join(products, "Release-iphoneos", "JarvisRunner-Runner.app"), scenario.get("days", 6.99),
                    scenario.get("frameworks", []))
elif tool == "xcrun" and args[:4] == ["devicectl", "device", "copy", "from"]:
    # One file out of an app's folder: the scenario says what is in which app.
    kept = scenario.get("files", {}).get(option("--domain-identifier"), {}).get(option("--source"))
    if kept is None or option("--domain-type") != "appDataContainer":
        print("ERROR: The specified file could not be found.")
        sys.exit(1)
    with open(option("--destination"), "w", encoding="utf-8") as f:
        f.write(kept)
elif tool == "xcrun":
    if "--show-sdk-version" in args:
        print(scenario.get("sdk", "27.2"))
    elif args[:3] == ["devicectl", "list", "devices"]:
        answer({"devices": scenario.get("devices", [])})
    elif args[:4] == ["devicectl", "device", "info", "processes"]:
        # One answer per call; the last one stays. `null`: the list cannot be read this time.
        turn = os.path.join(ROOT, "turn")
        n = int(open(turn, encoding="utf-8").read()) if os.path.exists(turn) else 0
        with open(turn, "w", encoding="utf-8") as f:
            f.write(str(n + 1))
        answers = scenario["processes"]
        now = answers[min(n, len(answers) - 1)]
        if now is None:
            sys.exit(1)
        answer({"runningProcesses": [
            {"processIdentifier": number, "executable": "file:///private/var/containers/Bundle/Application/X/" + path}
            for number, path in now
        ]})
elif tool == "install-xcodegen.sh":
    folder = os.path.join(os.environ["RUNNER_TEMP"], "xcodegen-9.9", "xcodegen", "bin")
    os.makedirs(folder, exist_ok=True)
    shutil.copy(__file__, os.path.join(folder, "xcodegen"))
elif tool == "install-cmake.sh":
    folder = os.path.join(args[0], "cmake-9.9-macos-universal", "CMake.app", "Contents", "bin")
    os.makedirs(folder, exist_ok=True)
    shutil.copy(__file__, os.path.join(folder, "cmake"))
elif tool == "rustup":
    print("\n".join(scenario.get("rust", ["aarch64-apple-ios", "aarch64-apple-ios-sim", "aarch64-apple-darwin"])))
elif tool == "defaults":
    sys.stdout.flush()
    sys.stdout.buffer.write(plistlib.dumps(scenario.get("xcode_settings", {})))
elif tool == "security":
    print(scenario.get("certificates", ""))
elif tool == "codesign":
    for a in args:
        if a.startswith("--extract-certificates="):
            with open(a.split("=", 1)[1] + "0", "wb") as f:
                f.write(b"leaf certificate")
