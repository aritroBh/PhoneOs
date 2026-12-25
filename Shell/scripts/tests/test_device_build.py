#!/usr/bin/env python3
"""Runs the real device-build.sh, with stand-ins for the tools of Xcode, up to the two packages
and their check (check-packages.py), on Linux and on a Mac:

    python3 Shell/scripts/tests/test_device_build.py

The stand-ins are this file too (`--as TOOL`). `xcodebuild` writes what Xcode 26.6
writes: a runner with Apple's test libraries and debug symbols inside, everything signed.
`codesign` takes signatures out and puts ad hoc ones in, as Apple's does.
"""
import json
import os
import plistlib
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path.insert(0, HERE)
from test_check_packages import ID, TESTS, info, program, signature  # noqa: E402

SCRIPTS = os.path.dirname(HERE)
OWN = "org.example.jarvis"
MEMORY = "com.apple.developer.kernel.increased-memory-limit"
APPLE = signature(ad_hoc=False)


# ---------------------------------------------------------------- the stand-ins
def sign_again(data, signed):
    """The same program with another signature, or with none."""
    cpu, _, kind, count, size, _, _ = struct.unpack_from("<7I", data, 4)
    commands, at = [], 32
    for _ in range(count):
        command, length = struct.unpack_from("<2I", data, at)
        if command != 0x1D:
            commands.append(data[at:at + length])
        at += length
    size = sum(map(len, commands)) + (16 if signed else 0)
    if signed:
        commands.append(struct.pack("<4I", 0x1D, 16, 32 + size, len(signed)))
    return struct.pack("<8I", 0xFEEDFACF, cpu, 0, kind, len(commands), size, 0, 0) + b"".join(commands) + (signed or b"")


def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)
    os.chmod(path, 0o755)


def codesign(args):
    path = args[-1]
    asks_for = None
    if "--entitlements" in args:
        with open(args[args.index("--entitlements") + 1], "rb") as f:
            asks_for = plistlib.load(f)
    if os.path.isdir(path):
        with open(os.path.join(path, "Info.plist"), "rb") as f:
            executable = plistlib.load(f)["CFBundleExecutable"]
        write(os.path.join(path, "_CodeSignature", "CodeResources"), b"x")
        path = os.path.join(path, executable)
    with open(path, "rb") as f:
        data = f.read()
    write(path, sign_again(data, None if "--remove-signature" in args else signature(asks_for)))


def xcodebuild(args, mode):
    products = os.path.join(args[args.index("-derivedDataPath") + 1], "Build", "Products")
    print("Command line invocation:\n    xcodebuild")
    if mode == "broken":
        sys.exit("x.swift:1:1: error: cannot find 'y' in scope")
    if args[-1] == "build":
        app = os.path.join(products, "Release-iphoneos", "Jarvis.app")
        write(app + "/Info.plist", info(OWN, "Jarvis", JarvisBuiltBundleId=OWN))
        write(app + "/Jarvis", program(signed=APPLE))
        appex = app + "/PlugIns/JarvisActivity.appex"
        write(appex + "/Info.plist", info(OWN + ".activity", "JarvisActivity"))
        write(appex + "/JarvisActivity", program(signed=APPLE))
    elif "JarvisRunner" in args:
        app = os.path.join(products, "Release-iphoneos", "JarvisRunner-Runner.app")
        write(app + "/Info.plist", info(OWN + ".runner.xctrunner", "JarvisRunner-Runner"))
        write(app + "/JarvisRunner-Runner", program(signed=APPLE))
        write(app + "/_CodeSignature/CodeResources", b"x")
        write(app + "/Frameworks/XCTest.framework/XCTest", program(signed=APPLE))
        tests = app + "/PlugIns/JarvisRunner.xctest"
        write(tests + "/Info.plist", info(OWN + ".runner", "JarvisRunner", JarvisBuiltBundleId=OWN))
        write(tests + "/JarvisRunner", program(signed=APPLE, **TESTS))
        write(tests + ".dSYM/Contents/Info.plist", info("com.apple.xcode.dsym." + OWN + ".runner", "JarvisRunner"))
        write(tests + ".dSYM/Contents/Resources/DWARF/JarvisRunner", program())


def stand_in(tool, args):
    with open(os.path.join(os.environ["FAKE"], "calls.jsonl"), "a", encoding="utf-8") as f:
        f.write(json.dumps([tool] + args) + "\n")
    if tool == "uname":
        print("Darwin")
    elif tool == "codesign":
        codesign(args)
    elif tool == "xcodebuild":
        xcodebuild(args, os.environ.get("FAKE_MODE"))
    elif tool == "file":
        with open(args[-1], "rb") as f:
            print("Mach-O 64-bit executable arm64" if f.read(4) == b"\xcf\xfa\xed\xfe" else "data")


# ---------------------------------------------------------------- the tests
class DeviceBuild(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="device build ")
        self.addCleanup(shutil.rmtree, self.root)
        self.shell = os.path.join(self.root, "Shell")
        self.out = os.path.join(self.root, "Down loads")
        shutil.copytree(SCRIPTS, os.path.join(self.shell, "scripts"), ignore=shutil.ignore_patterns("__pycache__"))
        for name in ("uname", "xcodebuild", "xcodegen", "codesign", "file"):
            write(os.path.join(self.root, "bin", name), ('#!/bin/sh\nexec "%s" "%s" --as %s "$@"\n' % (sys.executable, os.path.realpath(__file__), name)).encode())
        os.makedirs(os.path.join(self.shell, "Frameworks", "JarvisCoreFFI.xcframework"))
        self.text("project.yml", "targets:\n  Jarvis:\n    type: application\n    settings:\n        PRODUCT_BUNDLE_IDENTIFIER: $(JARVIS_BUNDLE_ID)\n"
                                 "  JarvisActivity:\n    type: app-extension\n    settings:\n        PRODUCT_BUNDLE_IDENTIFIER: $(JARVIS_BUNDLE_ID).activity\n")
        self.text("Config/Jarvis.xcconfig", "JARVIS_BUNDLE_ID = " + ID + "\n")
        self.text("Config/Local.xcconfig", "JARVIS_BUNDLE_ID = " + OWN + "\n")
        begin, end = '<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict>', "</dict></plist>\n"
        group = "<key>groups</key><string>group.$(JARVIS_BUNDLE_ID)</string>"
        self.text("App/Jarvis/Jarvis.entitlements", begin + "<key>" + MEMORY + "</key><true/>" + group + end)
        self.text("App/JarvisActivity/JarvisActivity.entitlements", begin + group + end)

    def text(self, name, text):
        path = os.path.join(self.shell, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)

    def build(self, mode="", *arguments):
        path = ":".join([os.path.join(self.root, "bin"), os.path.dirname(sys.executable), "/usr/bin", "/bin"])
        done = subprocess.run(["/bin/bash", os.path.join(self.shell, "scripts", "device-build.sh"), "--skip-bootstrap", "--out", self.out, *arguments],
                              env={"PATH": path, "FAKE": self.root, "FAKE_MODE": mode, "HOME": self.root},
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, check=False)
        self.said = done.stdout.decode()
        return done.returncode

    def signed(self):
        """What was signed ad hoc, in that order."""
        with open(os.path.join(self.root, "calls.jsonl"), encoding="utf-8") as f:
            calls = [json.loads(l) for l in f]
        return [os.path.basename(c[-1]) for c in calls if c[0] == "codesign" and "--sign" in c]

    def test_two_packages_in_order(self):
        """check-packages.py, which the script runs last, has looked at ids, entitlements,
        signatures and libraries; here is what it cannot see."""
        self.assertEqual(self.build(), 0, self.said)
        self.assertEqual(self.said.count(" ok\n"), 2, self.said)
        # From the inside out: signing an app first would break its signature with what follows.
        self.assertEqual(self.signed(), ["JarvisActivity.appex", "Jarvis.app", "JarvisRunner.xctest", "JarvisRunner-Runner.app"])
        with zipfile.ZipFile(os.path.join(self.out, "JarvisRunner-unsigned.ipa")) as z:
            self.assertFalse([n for n in z.namelist() if "Frameworks" in n or "dSYM" in n])
            tests = plistlib.loads(z.read("Payload/JarvisRunner-Runner.app/PlugIns/JarvisRunner.xctest/Info.plist"))
        self.assertEqual(tests["CFBundleIdentifier"], OWN + ".runner.xctrunner.tests")

    def test_other_files_in_the_folder_stay(self):
        """The folder was deleted with everything in it, also when the build then failed."""
        os.makedirs(os.path.join(self.out, "photos"))
        for name in ("thesis.txt", "photos/a.jpg", "Jarvis-unsigned.ipa"):
            write(os.path.join(self.out, name), b"old")
        for mode, code in (("broken", 2), ("", 0)):
            self.assertEqual(self.build(mode), code, self.said)
            for name in ("thesis.txt", "photos/a.jpg"):
                self.assertTrue(os.path.exists(os.path.join(self.out, name)), "%s is gone after a build that ended with %d" % (name, code))
            # A package of an earlier run must not pass for this one's.
            self.assertEqual(os.path.exists(os.path.join(self.out, "Jarvis-unsigned.ipa")), code == 0)

    def test_a_failed_build_shows_the_errors(self):
        self.assertEqual(self.build("broken"), 2)
        self.assertIn("error: cannot find 'y' in scope", self.said)
        self.assertIn("jarvis.log", self.said)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--as"]:
        stand_in(sys.argv[2], sys.argv[3:])
    else:
        unittest.main()
