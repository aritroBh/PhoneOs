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


def blob(magic, body):
    return struct.pack(">2I", magic, 8 + len(body)) + body


def signature(asks_for=None, ad_hoc=True):
    """What codesign writes: a list of parts, each with its place."""
    parts = [blob(0xFADE0C02, struct.pack(">2I", 0x20400, 0x2 if ad_hoc else 0) + b"directory"), blob(0xFADE0C01, b"\0\0\0\0"),
             blob(0xFADE0B01, b"" if ad_hoc else b"certificates")]
    if asks_for is not None:
        parts.append(blob(0xFADE7171, plistlib.dumps(asks_for)))
    at, index = 12 + 8 * len(parts), b""
    for i, part in enumerate(parts):
        index += struct.pack(">2I", i, at)
        at += len(part)
    return blob(0xFADE0CC0, struct.pack(">I", len(parts)) + index + b"".join(parts))


def program(cpu=ARM64, platform=IOS, signed=signature(), libraries=(), rpaths=()):
    commands = [struct.pack("<6I", 0x32, 24, platform, 0x1A0000, 0x1A0000, 0)] if platform else []
    commands += [text_command(0xC, l) for l in libraries] + [text_command(0x8000001C, r) for r in rpaths]
    size = sum(map(len, commands)) + (16 if signed else 0)
    if signed:
        commands.append(struct.pack("<4I", 0x1D, 16, 32 + size, len(signed)))
    return struct.pack("<8I", 0xFEEDFACF, cpu, 0, 2, len(commands), size, 0, 0) + b"".join(commands) + (signed or b"")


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
            tests + "Info.plist": info(ID + ".runner.xctrunner.tests", "JarvisRunner", JarvisBuiltBundleId=ID), tests + "JarvisRunner": program(**TESTS)}


class Packages(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.dir)
        self.project = os.path.join(self.dir, "project.yml")
        self.write_project("")

    def asks_for(self, target, text):
        """The target's entitlements, as they stand next to project.yml."""
        folder = os.path.join(self.dir, "App", target)
        os.makedirs(folder, exist_ok=True)
        with open(os.path.join(folder, target + ".entitlements"), "w", encoding="utf-8") as f:
            f.write("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>%s</dict></plist>\n" % text)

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

    def test_signatures(self):
        self.refuses("still has a signature of Xcode's inside",
                     runner=self.changed(runner_files(), **{"JarvisRunner-Runner": program(signed=signature(ad_hoc=False))}))
        self.refuses("has no signature; it has to be ad hoc signed", app=self.changed(app_files(), Jarvis=program(signed=None)))
        self.refuses("has no signature; it has to be ad hoc signed",
                     runner=self.changed(runner_files(), JarvisRunner=program(signed=None, **TESTS)))
        self.refuses("a signature was left", app={**app_files(), "Payload/Jarvis.app/embedded.mobileprovision": b"x"})
        self.refuses("cannot be read as a program", app={**app_files(), "Payload/Jarvis.app/x": program(signed=signature()[:30])})
        # What an ad hoc signature of a bundle consists of besides the program.
        self.assertEqual(self.check(app={**app_files(), "Payload/Jarvis.app/_CodeSignature/CodeResources": b"x"}), 0, self.said)

    def test_entitlements(self):
        """A sideloading tool gives an app only what its program asks for, so it must ask."""
        self.asks_for("Jarvis", "<key>memory</key><true/><key>groups</key><array><string>group.$(JARVIS_BUNDLE_ID)</string></array>"
                                "<key>keychain</key><string>$(AppIdentifierPrefix)$(JARVIS_BUNDLE_ID)</string>")
        wanted = {"memory": True, "groups": ["group." + ID], "keychain": "AAAAAAAAAA." + ID}
        good = self.changed(app_files(), Jarvis=program(signed=signature(wanted)))
        self.assertEqual(self.check(app=good), 0, self.said)
        self.refuses("Jarvis.app asks for nothing, expected")
        self.refuses("Jarvis.app asks for {'memory': True}, expected", app=self.changed(app_files(), Jarvis=program(signed=signature({"memory": True}))))
        self.refuses("JarvisRunner-Runner.app asks for {'memory': True}, expected nothing", app=good,
                     runner=self.changed(runner_files(), **{"JarvisRunner-Runner": program(signed=signature({"memory": True}))}))
        # An extension asks for its own.
        appex = "Payload/Jarvis.app/PlugIns/JarvisActivity.appex/"
        self.asks_for("JarvisActivity", "<key>groups</key><true/>")
        both = {**good, appex + "Info.plist": info(ID + ".activity", "JarvisActivity"), appex + "JarvisActivity": program(signed=signature({"groups": True}))}
        self.assertEqual(self.check(app=both), 0, self.said)
        self.refuses("JarvisActivity.appex asks for nothing", app={**both, appex + "JarvisActivity": program()})

    def test_a_folder_that_signing_tools_refuse(self):
        self.refuses("Extensions folder", app={**app_files(), "Payload/Jarvis.app/Extensions/X.appex/Info.plist": b"x"})

    def test_debug_symbols(self):
        symbols = "Payload/JarvisRunner-Runner.app/PlugIns/JarvisRunner.xctest.dSYM/Contents/Info.plist"
        self.refuses("debug symbols were left", runner={**runner_files(), symbols: b"x"})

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
        self.refuses("would not find each other", runner={**runner_files(), tests + "Info.plist": info(ID + ".runner.xctrunner.tests", "JarvisRunner")})
        self.refuses("JarvisRunner.xctest has the id dev.jarvis.app.runner, expected dev.jarvis.app.runner.xctrunner.tests",
                     runner={**runner_files(), tests + "Info.plist": info(ID + ".runner", "JarvisRunner", JarvisBuiltBundleId=ID)})

    def test_not_a_package(self):
        with open(os.path.join(self.dir, "x.ipa"), "wb") as f:
            f.write(b"not a zip")
        done = subprocess.run([sys.executable, "-I", CHECKER, "--id", ID, "--project", self.project, os.path.join(self.dir, "x.ipa"),
                               os.path.join(self.dir, "missing.ipa")], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False)
        self.assertEqual(done.returncode, 1)
        self.assertEqual(len(done.stdout.decode().strip().splitlines()), 2, done.stdout)


if __name__ == "__main__":
    unittest.main()
