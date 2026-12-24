#!/usr/bin/env python3
"""Attacks on install-on-iphone.sh and device-build.sh, with the fake Mac of
test_install_on_iphone.py: hostile names and folders, the wrong phone, what is left on the Mac,
and sentences that are not true.

    python3 Shell/scripts/tests/test_breakit_install.py

`expectedFailure` marks a fault that is still there; the test's text says what is wrong.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import unittest
import zlib

sys.dont_write_bytecode = True  # no __pycache__ next to the tests
import test_install_on_iphone as base
from test_install_on_iphone import JARVIS, RUNNER, SCRIPTS, TEAM, UDID, phone

PARTNERS = "00008150-00000000000000AA"
# Text a shell, printf or a terminal would act on, if anything handed it to one.
HOSTILE = ['$(touch PWNED)', '`touch PWNED`', '"; touch PWNED; echo "', "'; touch PWNED; echo '", "| touch PWNED", "%s%n%d", "\\", "-n", "*", "~"]


def by(link, a_phone):
    """How the phone is reached, as devicectl says it: `wired` or `localNetwork` (Wi-Fi)."""
    a_phone["connectionProperties"]["transportType"] = link
    return a_phone


class Mac(base.Mac):
    def pwned(self):
        return [os.path.join(d, n) for d, _, names in os.walk(self.root) for n in names if n.startswith("PWNED")]

    def installs(self):
        return self.calls("xcrun devicectl device install app")

    def says_nothing_like(self, *words):
        for w in words:
            self.assertNotIn(w, self.said)


class LeftOnTheMac(Mac):
    """A run through Xcode, which the script starts by itself when the runner does not stay open."""
    TYPED = "Meet me at 8, the door code is 4711"
    LINK = "https://example.org/letters/ada"
    KEY = "k4yk4yk4yk4yk4yk4yk4yk4yk4yk4yk4yk4yk4yk4yk="

    # What a real run wrote (this project's UI tests, run 185, Xcode 26.6, the same runner code):
    # on its output every text it typed and every address it opened; in its result bundle the same
    # again, and each launch with its environment, compressed (zstd there, zlib here).
    XCODEBUILD = r'''#!/usr/bin/env python3
import json, os, sys, zlib
args, root = sys.argv[1:], os.environ["FAKE_MAC"]
if "test-without-building" not in args:
    os.execv(sys.executable, [sys.executable, os.path.join(root, "other", "xcodebuild")] + args)
with open(os.path.join(root, "scenario.json"), encoding="utf-8") as f:
    done = json.load(f)["done"]
steps = ("Test Case '-[JarvisRunner.JarvisRunnerServeTests testServeUntilStopped]' started.\n"
         "    t =     3.51s Opening default application for URL " + done["link"] + "\n"
         "    t =    34.10s Type '" + done["typed"] + "' into Application 'com.apple.MobileSMS'\n")
launch = ("20:08:00.800 JarvisRunner-Runner[25190:78717] Launching <XCUIPlatformApplicationManager: 0x1052711e0> via platform with args: env:{\n"
          '    "JARVIS_RUNNER_KEY" = "' + done["key"] + '";\n}\n')
if "-resultBundlePath" in args:
    bundle = args[args.index("-resultBundlePath") + 1]
else:
    bundle = os.path.join(args[args.index("-derivedDataPath") + 1], "Logs", "Test", "Test-JarvisRunner.xcresult")
os.makedirs(os.path.join(bundle, "Data"))
with open(os.path.join(bundle, "Data", "data.0~x"), "wb") as f:
    f.write(zlib.compress((launch + steps).encode()))
with open(os.path.join(bundle, "database.sqlite3"), "w", encoding="utf-8") as f:
    f.write(steps)
sys.stdout.write(steps)
'''

    def run_through_xcode(self):
        other = os.path.join(self.fake, "other")
        os.makedirs(other)
        path = os.path.join(self.fake, "bin", "xcodebuild")
        shutil.move(path, other)
        with open(path, "w", encoding="utf-8") as f:
            f.write(self.XCODEBUILD)
        os.chmod(path, 0o755)
        self.scenario(done={"typed": self.TYPED, "link": self.LINK, "key": self.KEY})
        self.run_script("--through-xcode")
        self.assertEqual(self.code, 0, self.said)

    def left_with(self, *texts):
        """The files under build/iphone that hold one of the texts, also when compressed."""
        found = []
        for folder, _, names in os.walk(os.path.join(self.shell, "build", "iphone")):
            for name in names:
                with open(os.path.join(folder, name), "rb") as f:
                    data = f.read()
                try:
                    data += zlib.decompress(data)
                except zlib.error:
                    pass
                if any(t.encode() in data for t in texts):
                    found.append(os.path.relpath(os.path.join(folder, name), self.shell))
        return found

    @unittest.expectedFailure
    def test_what_jarvis_typed_and_opened_is_not_kept(self):
        """Every text Jarvis types and every address it opens stays in logs/through-xcode.log and
        in the result bundle, for as long as the folder is there."""
        self.run_through_xcode()
        self.assertEqual(self.left_with(self.TYPED, self.LINK), [])

    @unittest.expectedFailure
    def test_the_runners_key_is_not_kept(self):
        """The key is in the result bundle, because XCTest writes down the environment of every
        launch; a plain search (`grep -r JARVIS_RUNNER_KEY`, docs/spikes/S1-runner.md) does not
        see it there."""
        self.run_through_xcode()
        self.assertEqual(self.left_with(self.KEY), [])

    @unittest.expectedFailure
    def test_the_log_the_owner_is_asked_to_send_does_not_name_them(self):
        """Xcode writes the Apple ID (an e-mail address) next to every signature it makes, and the
        script asks for that log without a word about it."""
        self.scenario(fail={"-scheme Jarvis ": "Command line invocation:\n    xcodebuild ...\n"
                            "    Signing Identity:     \"Apple Development: ada.lovelace@example.org (QQQQQQQQQQ)\"\n"
                            "Foo.swift:1:1: error: something new"})
        self.run_script()
        self.stops("send the log")
        with open(re.search(r"Full log: (.*)", self.said).group(1), encoding="utf-8") as f:
            self.assertNotIn("ada.lovelace@example.org", f.read())


class TheRightPhone(Mac):
    @unittest.expectedFailure
    def test_the_phone_on_the_cable_that_is_not_trusted_yet_is_not_passed_over_for_one_on_the_wifi(self):
        """A paired iPhone on the same Wi-Fi counts as "the connected one" when the one on the cable
        still has to be trusted: both apps are installed and the runner started on it, unasked."""
        self.scenario(devices=[by("wired", phone(pairing="unpaired")), by("localNetwork", phone("Partner's iPhone", PARTNERS))])
        self.run_script()
        self.assertEqual(self.installs(), [], self.said)

    @unittest.expectedFailure
    def test_a_refresh_goes_to_the_phone_that_has_jarvis_or_nowhere(self):
        """The script does not remember which iPhone it installed on. When that one is not
        connected, a refresh installs on whichever other one is within reach."""
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        self.scenario(devices=[phone(tunnel="unavailable"), by("localNetwork", phone("Partner's iPhone", PARTNERS))])
        self.run_script("--refresh")
        self.assertEqual(self.installs(), [], self.said)

    @unittest.expectedFailure
    def test_two_phones_with_one_name_can_be_told_apart(self):
        """The advice is to say which one by its name, and the names are the same; the ids, which
        `--device` takes too, are not shown."""
        two = [phone("iPhone", "00008150-0000000000000001"), phone("iPhone", "00008150-0000000000000002")]
        self.scenario(devices=two)
        self.run_script()
        self.stops("more than one iPhone")
        self.says("00008150-0000000000000001", "00008150-0000000000000002")


class WhatItSays(Mac):
    def pasted(self, command):
        """What a terminal makes of the command: the calls it leads to."""
        self.scenario()
        subprocess.run(["/bin/bash", "-c", command], cwd=self.root, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False,
                       env={"PATH": os.path.join(self.fake, "bin") + ":/usr/bin:/bin", "FAKE_MAC": self.fake})
        path = os.path.join(self.fake, "calls.jsonl")
        if not os.path.exists(path):
            return []
        with open(path, encoding="utf-8") as f:
            return [json.loads(l) for l in f]

    @unittest.expectedFailure
    def test_the_command_for_pairing_is_safe_to_paste_whatever_the_phone_is_called(self):
        """The name of the iPhone, which anyone who holds it can choose, stands unquoted inside a
        command the owner is told to run."""
        for name in ['x"; touch PWNED; echo "', "$(touch PWNED)", "`touch PWNED`", 'Ada\'s "work" phone']:
            self.scenario(devices=[phone(name, pairing="unpaired")])
            self.run_script()
            self.stops("does not trust this Mac yet")
            calls = self.pasted(re.search(r"If it does not ask: (.*)", self.said).group(1))
            self.assertEqual(self.pwned(), [], name)
            self.assertEqual([c[:-1] for c in calls], [["xcrun", "devicectl", "manage", "pair", "--device"]], name)
            self.assertIn(calls[0][-1], (name, UDID))

    @unittest.expectedFailure
    def test_a_jarvis_that_ran_before_is_not_taken_for_a_new_one(self):
        """When the first list of processes cannot be read, any Jarvis on the iPhone counts as
        opened by the runner: "The runner is running and has opened Jarvis" while the runner still
        waits for the passcode."""
        self.scenario(processes=[None, [[60, JARVIS], [70, RUNNER]]])
        self.run_script("--start", "--bundle-id", "org.example.jarvis")
        self.says_nothing_like("has opened Jarvis.")

    @unittest.expectedFailure
    def test_a_settings_file_it_cannot_read_is_said_like_everything_else(self):
        """"When it stops, it says why and what to do" (docs/INSTALL.md): not for a Local.xcconfig
        that another editor saved in another encoding; there it ends with a line of Python's."""
        with open(self.local, "wb") as f:
            f.write("// für mich\nDEVELOPMENT_TEAM = A1B2C3D4E5\n".encode("latin-1"))
        self.run_script()
        self.stops("Local.xcconfig")

    @unittest.expectedFailure
    def test_a_log_cannot_drive_the_terminal(self):
        """Error lines are copied from a log to the terminal with their control characters."""
        self.scenario(fail={"install app": "ERROR: \x1b]0;gone\x07\x1b[2Ksomething new"})
        self.run_script()
        self.stops("something new")
        self.says_nothing_like("\x1b", "\x07")


class WhatItBuilds(Mac):
    @unittest.expectedFailure
    def test_a_changed_setting_of_the_owners_is_built(self):
        """Git ignores Config/Local.xcconfig, so the check for changes does not see it: "Nothing
        changed since the last build", and the old build is installed."""
        with open(self.local, "w", encoding="utf-8") as f:
            f.write("SWIFT_ACTIVE_COMPILATION_CONDITIONS = ONE\n")
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        with open(self.local, "a", encoding="utf-8") as f:
            f.write("SWIFT_ACTIVE_COMPILATION_CONDITIONS = TWO\n")
        self.scenario()
        self.run_script()
        self.assertEqual(len(self.calls("xcodebuild -project")), 2, self.said)

    @unittest.expectedFailure
    def test_newer_sources_in_a_folder_that_git_ignores_are_built(self):
        """Sources from a .zip, unpacked inside another git folder that ignores them (a home folder
        kept in git): git answers for that folder, nothing ever changes, and an update is not built."""
        shutil.rmtree(os.path.join(self.root, "repo", ".git"))
        with open(os.path.join(self.root, ".gitignore"), "w", encoding="utf-8") as f:
            f.write("*\n!.gitignore\n")
        git = ["git", "-C", self.root, "-c", "user.name=t", "-c", "user.email=t@example.com"]
        for arguments in (["init", "-q"], ["add", ".gitignore"], ["commit", "-q", "-m", "x"]):
            subprocess.run(git + arguments, check=True)
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        with open(os.path.join(self.shell, "New.swift"), "w", encoding="utf-8") as f:
            f.write("let fixed = true\n")
        self.scenario()
        self.run_script()
        self.assertEqual(len(self.calls("xcodebuild -project")), 2, self.said)


class HostileText(Mac):
    """Claims that hold: nothing that comes from a phone, a folder, an argument, a settings file or
    Xcode is ever run."""

    def test_folder_names(self):
        folder = os.path.join(self.root, "a'b \"c\" $(touch PWNED) `touch PWNED` é 日本 %s \\n ; & #")
        os.makedirs(folder)
        shutil.move(os.path.join(self.root, "repo"), folder)
        self.shell = os.path.join(folder, "repo", "Shell")
        self.local = os.path.join(self.shell, "Config", "Local.xcconfig")
        for arguments in ((), ("--refresh",), ("--start",), ("--through-xcode",), ("--dry-run",)):
            self.scenario(frameworks=["XCTest.framework"])
            self.run_script(*arguments)
            self.assertEqual(self.code, 0, self.said)
        self.assertEqual(self.pwned(), [])
        self.assertIn("DEVELOPMENT_TEAM = " + TEAM, self.config())

    def test_phone_names(self):
        for name in HOSTILE:
            self.scenario(devices=[phone(name), phone("another", PARTNERS)])
            self.run_script("--device", name)
            self.assertEqual(self.code, 0, "%s: %s" % (name, self.said))
            self.assertEqual({c.split(" --device ")[1].split()[0] for c in self.installs()}, {UDID}, name)
        self.assertEqual(self.pwned(), [])

    def test_other_fields_of_a_phone(self):
        odd = "x\ty\nz\x1b[31m\u202e\u2028"
        self.scenario(devices=[phone(odd, os_version="a[$(touch PWNED)]", mode=odd)])
        self.run_script("--start", "--bundle-id", "org.example.jarvis")
        self.scenario(devices=[phone(odd, pairing="unpaired"), phone(odd, PARTNERS, tunnel="unavailable")])
        self.run_script()
        self.says_nothing_like("\x1b", "\u202e", "\t")
        self.assertEqual(self.pwned(), [])

    def test_arguments_and_settings(self):
        for arguments in (["--team", "A1B2C3D4E5\nX = 1"], ["--team", "$(touch PWNED)"], ["--bundle-id", "a.b\nDEVELOPMENT_TEAM = " + TEAM],
                          ["--bundle-id", "a.$(touch PWNED)"], ["--bundle-id", "a.b.*"]):
            self.run_script(*arguments)
            self.assertEqual(self.code, 2, self.said)
            self.assertEqual(self.calls("xcrun"), [])
        with open(self.local, "w", encoding="utf-8") as f:
            f.write("JARVIS_BUNDLE_ID = $(touch${IFS}PWNED).x\nDEVELOPMENT_TEAM = `touch${IFS}PWNED`\n")
        for arguments in ((), ("--start",), ("--dry-run",)):
            self.scenario()
            self.run_script(*arguments)
        self.assertEqual(self.pwned(), [])

    def test_what_xcode_says(self):
        text = "error: $(touch PWNED) `touch PWNED` %s%n \\t \"quoted\""
        self.scenario(xcode="27.2; touch PWNED", fail={"-scheme Jarvis ": "Command line invocation:\n" + text})
        self.run_script()
        self.stops(text)
        self.assertEqual(self.pwned(), [])


class DeviceBuild(Mac):
    @unittest.expectedFailure
    def test_a_folder_given_for_the_packages_keeps_what_is_in_it(self):
        """`--out DIR` ("where the .ipa files and logs go") deletes DIR with everything in it first:
        `--out ~/Downloads` empties the downloads."""
        scripts = os.path.join(self.shell, "scripts")
        for name in ("device-build.sh", "check-packages.py"):
            shutil.copy(os.path.join(SCRIPTS, name), scripts)
        os.makedirs(os.path.join(self.shell, "Frameworks", "JarvisCoreFFI.xcframework"))
        downloads = os.path.join(self.root, "Downloads")
        os.makedirs(downloads)
        mine = os.path.join(downloads, "thesis.txt")
        with open(mine, "w", encoding="utf-8") as f:
            f.write("mine\n")
        self.scenario(fail={"-scheme Jarvis ": "error: stops here"})
        subprocess.run(["/bin/bash", os.path.join(scripts, "device-build.sh"), "--skip-bootstrap", "--out", downloads], cwd=self.root,
                       env={"PATH": os.path.join(self.fake, "bin") + ":/usr/bin:/bin", "HOME": self.home, "FAKE_MAC": self.fake},
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60, check=False)
        self.assertTrue(os.path.exists(mine), "the owner's file is gone")


if __name__ == "__main__":
    unittest.main(verbosity=1 if "-v" not in sys.argv else 2)
