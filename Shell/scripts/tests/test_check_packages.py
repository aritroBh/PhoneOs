#!/usr/bin/env python3
"""check-packages.py on packages made here, a good pair and one per mistake:

    python3 Shell/scripts/tests/test_check_packages.py
"""
import os
import plistlib
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
CHECKER = os.path.join(os.path.dirname(HERE), "check-packages.py")
ID = "dev.jarvis.app"
ARM64, X86_64 = 0x0100000C, 0x01000007
IOS, SIMULATOR = 2, 7
PHONE = ["/System/Developer/Library/Frameworks", "/System/Developer/Library/PrivateFrameworks", "/System/Developer/usr/lib"]


def text_command(command, text):
    body = text.encode() + b"\0"
    body += b"\0" * (-(12 + len(body)) % 8)
    return struct.pack("<3I", command, 12 + len(body), 12) + body


def program(cpu=ARM64, platform=IOS, signed=False, libraries=(), rpaths=()):
    commands = [struct.pack("<6I", 0x32, 24, platform, 0x1A0000, 0x1A0000, 0)] if platform else []
    commands += [text_command(0xC, l) for l in libraries] + [text_command(0x8000001C, r) for r in rpaths]
    if signed:
        commands.append(struct.pack("<4I", 0x1D, 16, 0, 0))
    body = b"".join(commands)
    return struct.pack("<8I", 0xFEEDFACF, cpu, 0, 2, len(commands), len(body), 0, 0) + body


def fat(*parts):
    header, body, at = struct.pack(">2I", 0xCAFEBABE, len(parts)), b"", 4096
    for cpu, data in parts:
        header += struct.pack(">5I", cpu, 0, at + len(body), len(data), 12)
        body += data
    return header.ljust(4096, b"\0") + body


def info(bundle_id, executable, **more):
    return plistlib.dumps({"CFBundleIdentifier": bundle_id, "CFBundleExecutable": executable, **more})


TESTS = dict(libraries=["@rpath/XCTest.framework/XCTest", "/usr/lib/libSystem.B.dylib"], rpaths=["@loader_path/Frameworks"] + PHONE)


def app_files():
    root = "Payload/Jarvis.app/"
    return {root + "Info.plist": info(ID, "Jarvis", JarvisBuiltBundleId=ID), root + "Jarvis": program(), root + "Assets.car": b"BOMStore"}


def runner_files():
    root = "Payload/JarvisRunner-Runner.app/"
    tests = root + "PlugIns/JarvisRunner.xctest/"
    return {root + "Info.plist": info(ID + ".runner.xctrunner", "JarvisRunner-Runner"), root + "JarvisRunner-Runner": program(),
            tests + "Info.plist": info(ID + ".runner", "JarvisRunner", JarvisBuiltBundleId=ID), tests + "JarvisRunner": program(**TESTS)}


class Packages(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.dir)
        self.project = os.path.join(self.dir, "project.yml")
        self.write_project("")

    def write_project(self, more):
        with open(self.project, "w", encoding="utf-8") as f:
            f.write("name: Jarvis\ntargets:\n  Jarvis:\n    type: application\n    settings:\n      base:\n"
                    "        PRODUCT_BUNDLE_IDENTIFIER: $(JARVIS_BUNDLE_ID)\n" + more + "schemes:\n  Jarvis:\n    type: app-extension\n")

    def pack(self, name, files, plain=()):
        path = os.path.join(self.dir, name)
        with zipfile.ZipFile(path, "w") as z:
            for n, data in files.items():
                entry = zipfile.ZipInfo(n)
                entry.external_attr = (0o100644 if n in plain or n.endswith(".plist") else 0o100755) << 16
                z.writestr(entry, data)
        return path

    def check(self, app=None, runner=None, **options):
        done = subprocess.run([sys.executable, "-I", CHECKER, "--id", options.get("id", ID), "--project", self.project,
                               self.pack("a.ipa", app or app_files(), options.get("plain", ())), self.pack("r.ipa", runner or runner_files())],
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False)
        self.said = done.stdout.decode()
        return done.returncode

    def refuses(self, words, **packages):
        self.assertEqual(self.check(**packages), 1, "accepted although: %s\n%s" % (words, self.said))
        self.assertIn(words, self.said)
        # The one mistake is the one problem: nothing else is wrong with the package.
        self.assertEqual(self.said.count("\n  - "), 1, self.said)

    def changed(self, files, **changes):
        out = dict(files)
        for ending, data in changes.items():
            key = [k for k in out if k.endswith("/" + ending.replace("__", "."))]
            self.assertEqual(len(key), 1, (ending, list(out)))
            out[key[0]] = data
        return out

    def test_a_good_pair(self):
        self.assertEqual(self.check(), 0, self.said)
        self.assertEqual(self.said.count(" ok\n"), 2, self.said)

    def test_programs_for_something_else(self):
        self.refuses("Jarvis is built for iOS simulator", app=self.changed(app_files(), Jarvis=program(platform=SIMULATOR)))
        self.refuses("not arm64", app=self.changed(app_files(), Jarvis=program(cpu=X86_64)))
        self.refuses("no named system", app=self.changed(app_files(), Jarvis=program(platform=None)))
        library = {**app_files(), "Payload/Jarvis.app/Frameworks/X.framework/X": program(platform=SIMULATOR)}
        self.refuses("X.framework/X is built for iOS simulator", app=library)
        both = self.changed(app_files(), Jarvis=fat((ARM64, program()), (ARM64, program(platform=SIMULATOR))))
        self.assertEqual(self.check(app=both), 1)
        self.assertIn("Jarvis is built for iOS simulator", self.said)
        self.assertIn("2 architectures", self.said)
        self.refuses("cannot be read as a program", app={**app_files(), "Payload/Jarvis.app/x": program()[:40]})

    def test_leftover_signatures(self):
        self.refuses("still has a signature inside", runner=self.changed(runner_files(), **{"JarvisRunner-Runner": program(signed=True)}))
        self.refuses("a signature was left", app={**app_files(), "Payload/Jarvis.app/_CodeSignature/CodeResources": b"x"})
        self.refuses("a signature was left", app={**app_files(), "Payload/Jarvis.app/embedded.mobileprovision": b"x"})

    def test_ids(self):
        app, root = app_files(), "Payload/Jarvis.app/"
        self.refuses("has the id org.example.x, expected " + ID, app={**app, root + "Info.plist": info("org.example.x", "Jarvis", JarvisBuiltBundleId=ID)})
        self.refuses("would not find each other", app={**app, root + "Info.plist": info(ID, "Jarvis")})
        self.refuses("would not find each other", app={**app, root + "Info.plist": info(ID, "Jarvis", JarvisBuiltBundleId="$(JARVIS_BUNDLE_ID)")})
        self.assertEqual(self.check(id="org.example.x"), 1)

    def test_structure(self):
        self.refuses("one app in Payload/, found 0", app={"Jarvis.app/Info.plist".replace("Jarvis.app", "Payload/Jarvis"): b"x"})
        self.assertEqual(self.check(app={**app_files(), "Payload/Other.app/Info.plist": b"x"}), 1)
        self.refuses("outside Payload/", app={**app_files(), "iTunesMetadata.plist": b"x"})
        self.refuses("names a program that is not there", app={k: v for k, v in app_files().items() if not k.endswith("/Jarvis")})
        self.refuses("is not executable", plain=["Payload/Jarvis.app/Jarvis"])
        self.refuses("no readable Info.plist", app={**app_files(), "Payload/Jarvis.app/Info.plist": b"not a list"})

    def test_extensions(self):
        self.write_project("  JarvisActivity:\n    # the Live Activity\n    type: app-extension\n    settings:\n      base:\n"
                           "        PRODUCT_BUNDLE_IDENTIFIER: $(JARVIS_BUNDLE_ID).activity\n")
        self.refuses("the extension dev.jarvis.app.activity is not inside the app")
        appex = "Payload/Jarvis.app/PlugIns/JarvisActivity.appex/"
        good = {**app_files(), appex + "Info.plist": info(ID + ".activity", "JarvisActivity"), appex + "JarvisActivity": program()}
        self.assertEqual(self.check(app=good), 0, self.said)
        wrong = {**good, appex + "Info.plist": info("org.example.activity", "JarvisActivity")}
        self.assertEqual(self.check(app=wrong), 1)
        self.assertIn("must continue the app's", self.said)
        self.refuses("built for iOS simulator", app={**good, appex + "JarvisActivity": program(platform=SIMULATOR)})

    def test_the_form_that_starts_without_xcode(self):
        root = "Payload/JarvisRunner-Runner.app/"
        self.refuses("carries its own libraries (XCTest.framework, libXCTestSwiftSupport.dylib)",
                     runner={**runner_files(), root + "Frameworks/XCTest.framework/XCTest": program(), root + "Frameworks/libXCTestSwiftSupport.dylib": program()})
        tests = root + "PlugIns/JarvisRunner.xctest/"
        self.refuses("does not look for libraries in /System/Developer/usr/lib",
                     runner={**runner_files(), tests + "JarvisRunner": program(libraries=["@rpath/libXCTestSwiftSupport.dylib"], rpaths=PHONE[:2])})
        self.refuses("must hold one test bundle, found 0", runner={k: v for k, v in runner_files().items() if ".xctest/" not in k})
        self.refuses("would not find each other", runner={**runner_files(), tests + "Info.plist": info(ID + ".runner", "JarvisRunner")})

    def test_not_a_package(self):
        with open(os.path.join(self.dir, "x.ipa"), "wb") as f:
            f.write(b"not a zip")
        done = subprocess.run([sys.executable, "-I", CHECKER, "--id", ID, "--project", self.project, os.path.join(self.dir, "x.ipa"),
                               os.path.join(self.dir, "missing.ipa")], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False)
        self.assertEqual(done.returncode, 1)
        self.assertEqual(len(done.stdout.decode().strip().splitlines()), 2, done.stdout)


if __name__ == "__main__":
    unittest.main()
