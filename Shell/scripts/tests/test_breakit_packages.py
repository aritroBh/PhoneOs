#!/usr/bin/env python3
"""Packages that cannot work, and files that are not what they say, given to check-packages.py:

    python3 Shell/scripts/tests/test_breakit_packages.py

`expectedFailure` marks a package that is accepted although it cannot start on an iPhone; the
test's text says why it cannot.
"""
import random
import struct
import sys
import unittest

sys.dont_write_bytecode = True  # no __pycache__ next to the tests
import test_check_packages as base
from test_check_packages import ARM64, ID, IOS, PHONE, app_files, fat, info, program, runner_files, signature

APP = "Payload/Jarvis.app/"
RUNNER = "Payload/JarvisRunner-Runner.app/"
TESTS = RUNNER + "PlugIns/JarvisRunner.xctest/"
XCTEST = "@rpath/XCTest.framework/XCTest"


class Packages(base.Packages):
    def refused(self, **packages):
        self.assertEqual(self.check(**packages), 1, "accepted: " + self.said)


# The good pair and one mistake each are the other file's tests: they run there.
for name in [n for n in dir(base.Packages) if n.startswith("test_")]:
    setattr(Packages, name, None)


class CannotStart(Packages):
    @unittest.expectedFailure
    def test_a_copy_of_apples_libraries_inside_the_test_bundle(self):
        """The test bundle looks into its own Frameworks folder before it looks where the iPhone
        has them (project.yml), so a copy there is the one that is loaded; only the folder of the
        app around it is checked, and emptied by the scripts."""
        self.refused(runner={**runner_files(), TESTS + "Frameworks/XCTest.framework/XCTest": program()})

    @unittest.expectedFailure
    def test_a_runner_that_needs_a_library_nobody_has(self):
        """device-build.sh and install-on-iphone.sh delete the runner's whole Frameworks folder. A
        library of Jarvis's own in it goes too; the test bundle still asks for it, and the runner
        ends at its start."""
        needs = program(libraries=[XCTEST, "@rpath/OnDeviceModel.framework/OnDeviceModel"], rpaths=["@loader_path/Frameworks"] + PHONE)
        self.refused(runner={**runner_files(), TESTS + "JarvisRunner": needs})

    @unittest.expectedFailure
    def test_an_app_without_a_library_it_needs(self):
        """The same for the app: a library by a search path that is in no folder of the package."""
        needs = program(libraries=["@rpath/OnDeviceModel.framework/OnDeviceModel"], rpaths=["@executable_path/Frameworks"])
        self.refused(app={**app_files(), APP + "Jarvis": needs})

    @unittest.expectedFailure
    def test_a_runner_whose_own_program_does_not_find_apples_libraries(self):
        """Only the test bundle is asked where it looks. The program around it needs XCTest as well
        (Xcode 26.6 makes it so that it finds the iPhone's; nothing would say when that changes)."""
        self.refused(runner={**runner_files(), RUNNER + "JarvisRunner-Runner": program(libraries=[XCTEST], rpaths=["@executable_path/Frameworks"])})

    @unittest.expectedFailure
    def test_packages_for_a_newer_ios_than_the_guide_promises(self):
        """docs/INSTALL.md: "An iPhone with iOS 26 or newer"."""
        self.refused(app={**app_files(), APP + "Info.plist": info(ID, "Jarvis", JarvisBuiltBundleId=ID, MinimumOSVersion="99.0")})


class DamagedPrograms(Packages):
    def test_every_damaged_program_ends_in_an_answer(self):
        """Lengths, counts and offsets that point anywhere: a line per problem or "ok", never a
        Python error, never an endless loop."""
        good = [program(libraries=[XCTEST], rpaths=PHONE), fat((ARM64, program())), program(signed=signature({"a": [True, "b"]})),
                program(signed=signature(ad_hoc=False))]
        chance = random.Random(4711)
        files = {}
        for n in range(400):
            data = bytearray(chance.choice(good))
            for _ in range(chance.randint(1, 4)):
                at = chance.randrange(4, len(data) - 4)
                data[at:at + 4] = chance.choice([b"\xff\xff\xff\xff", b"\0\0\0\0", b"\0\0\0\x80", struct.pack("<I", chance.getrandbits(32))])
            files[APP + "damaged/%d" % n] = bytes(data[:chance.randrange(8, len(data) + 1)])
        self.check(app={**app_files(), **files})
        self.assertNotIn("Traceback", self.said)
        self.assertIn("a.ipa: ", self.said)

    def test_a_program_that_names_more_than_it_has(self):
        header = struct.pack("<8I", 0xFEEDFACF, ARM64, 0, 2, 0xFFFFFFFF, 0xFFFFFFFF, 0, 0)
        for data in (header, header + struct.pack("<6I", 0x32, 24, IOS, 0, 0, 0), struct.pack(">2I", 0xCAFEBABE, 0xFFFFFFFF),
                     struct.pack(">7I", 0xCAFEBABE, 1, ARM64, 0, 0xFFFFFF00, 0xFFFFFFFF, 0)):
            self.refused(app={**app_files(), APP + "Jarvis": data})
            self.assertNotIn("Traceback", self.said)


if __name__ == "__main__":
    unittest.main(verbosity=1 if "-v" not in sys.argv else 2)
