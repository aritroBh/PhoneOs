#!/usr/bin/env python3
"""Runs the real install-on-iphone.sh and its reader (lib/iphone.py) against fake Mac tools
(fake_mac.py), on Linux and on a Mac:

    python3 Shell/scripts/tests/test_install_on_iphone.py
"""
import atexit
import concurrent.futures
import datetime
import hashlib
import json
import os
import plistlib
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPTS = os.path.dirname(HERE)
UDID = "00008150-000A1B2C3D4E001C"
TEAM, OTHER = "A1B2C3D4E5", "Z9Y8X7W6V5"
TOOLS = ["uname", "xcodebuild", "xcrun", "xcodegen", "rustup", "cargo", "defaults", "security", "codesign", "sleep", "open", "cmake"]
JARVIS, RUNNER = "Jarvis.app/Jarvis", "JarvisRunner-Runner.app/JarvisRunner-Runner"
ME = "~/PhoneOs/Shell/scripts/install-on-iphone.sh"
MEMORY = "com.apple.developer.kernel.increased-memory-limit"
# Calls that change nothing: what a dry run may make.
READS = ("uname", "xcodebuild -version", "xcodebuild -checkFirstLaunchStatus", "xcrun --sdk iphoneos --show-sdk-version",
         "xcrun devicectl list devices", "rustup target list --installed", "defaults export", "security find-certificate")


def every_mac_has():
    """The PATH of a new Mac. A Linux machine may have CMake or Rust in the same folders: then a
    folder with links to all the rest."""
    folders, others = ["/usr/bin", "/bin"], ("cmake", "xcodegen", "rustup", "cargo")
    if not any(shutil.which(tool, path=":".join(folders)) for tool in others):
        return ":".join(folders)
    linked = tempfile.mkdtemp(prefix="base-")
    atexit.register(shutil.rmtree, linked)
    for folder in folders:
        for tool in os.listdir(folder):
            if tool not in others and not os.path.lexists(os.path.join(linked, tool)):
                os.symlink(os.path.join(folder, tool), os.path.join(linked, tool))
    return linked


BASE = every_mac_has()


def phone(name="My iPhone", udid=UDID, os_version="27.1", mode="enabled", pairing="paired", tunnel="disconnected", kind="iPhone"):
    return {
        "identifier": "5B1E0000-0000-0000-0000-000000000000",
        "hardwareProperties": {"platform": "iOS", "deviceType": kind, "udid": udid, "reality": "physical", "marketingName": "iPhone 17 Pro Max"},
        "deviceProperties": {"name": name, "osVersionNumber": os_version, "developerModeStatus": mode},
        "connectionProperties": {"pairingState": pairing, "tunnelState": tunnel, "transportType": "wired"},
    }


def accounts(*teams):
    return {"IDEProvisioningTeams": {"account": [{"teamID": t, "teamName": n, "isFreeProvisioningTeam": True} for t, n in teams]}}


ONE_TEAM = accounts((TEAM, "Somebody (Personal Team)"))
# The process lists of a start that works: before it, then the runner alone, then both.
GOOD_START = [[], [[70, RUNNER]], [[70, RUNNER], [71, JARVIS]]]


class Mac(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="jarvis install ")  # a space, as in many people's folders
        self.addCleanup(shutil.rmtree, self.root)
        self.fake = os.path.join(self.root, "fake")
        self.temporary = os.path.join(self.root, "tmp")
        os.makedirs(self.temporary)
        self.home = os.path.join(self.root, "home")
        self.repo = os.path.join(self.home, "PhoneOs")
        self.shell = os.path.join(self.repo, "Shell")
        scripts = os.path.join(self.shell, "scripts")
        for folder in (self.fake, os.path.join(self.repo, "core"), os.path.join(scripts, "lib"), os.path.join(self.shell, "Config")):
            os.makedirs(folder)
        shutil.copy(os.path.join(SCRIPTS, "install-on-iphone.sh"), scripts)
        shutil.copy(os.path.join(SCRIPTS, "lib", "iphone.py"), os.path.join(scripts, "lib"))
        shutil.copy(os.path.join(SCRIPTS, "..", "..", "core", "rust-toolchain.toml"), os.path.join(self.repo, "core"))
        for script in ("bootstrap.sh", "install-xcodegen.sh", "install-cmake.sh"):
            shutil.copy(os.path.join(HERE, "fake_mac.py"), os.path.join(scripts, script))
            os.chmod(os.path.join(scripts, script), 0o755)
        with open(os.path.join(self.shell, "project.yml"), "w", encoding="utf-8") as f:
            f.write("name: Jarvis\n")
        self.rights = os.path.join(self.shell, "App", "Jarvis", "Jarvis.entitlements")
        os.makedirs(os.path.dirname(self.rights))
        with open(self.rights, "wb") as f:
            plistlib.dump({MEMORY: True, "com.apple.security.application-groups": ["group.$(JARVIS_BUNDLE_ID)"]}, f)
        with open(os.path.join(self.repo, ".gitignore"), "w", encoding="utf-8") as f:
            f.write("Shell/build/\nShell/Config/Local.xcconfig\n")
        for tool in TOOLS:
            self.add_tool(tool)
        # By a way of its own: next to a Mac's git from Homebrew there may be a real cargo.
        git = os.path.join(self.fake, "bin", "git")
        with open(git, "w", encoding="utf-8") as f:
            f.write('#!/bin/sh\nexec "%s" "$@"\n' % shutil.which("git"))
        os.chmod(git, 0o755)
        self.local = os.path.join(self.shell, "Config", "Local.xcconfig")
        self.git("init", "-q")
        self.commit()
        self.scenario()

    def add_tool(self, tool):
        path = os.path.join(self.fake, "bin", tool)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        shutil.copy(os.path.join(HERE, "fake_mac.py"), path)
        os.chmod(path, 0o755)

    def git(self, *arguments):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", *arguments], cwd=self.repo, check=True)

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "x")

    def scenario(self, **changes):
        self.now = {"devices": [phone()], "xcode_settings": ONE_TEAM, "processes": GOOD_START}
        self.now.update(changes)
        with open(os.path.join(self.fake, "scenario.json"), "w", encoding="utf-8") as f:
            json.dump(self.now, f)
        for name in ("calls.jsonl", "turn"):
            path = os.path.join(self.fake, name)
            if os.path.exists(path):
                os.remove(path)

    def run_script(self, *arguments, home=None):
        # Only what every Mac has besides the fakes.
        path = os.path.join(self.fake, "bin") + ":" + BASE
        done = subprocess.run(
            ["/bin/bash", os.path.join(self.shell, "scripts", "install-on-iphone.sh"), *arguments], cwd=self.root,
            env={"PATH": path, "HOME": home or self.home, "FAKE_MAC": self.fake, "LANG": "C.UTF-8", "TZ": "UTC", "TMPDIR": self.temporary},
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300, check=False)
        self.said = done.stdout.decode("utf-8")
        self.code = done.returncode
        return self.said

    def calls(self, start=""):
        path = os.path.join(self.fake, "calls.jsonl")
        if not os.path.exists(path):
            return []
        with open(path, encoding="utf-8") as f:
            said = [" ".join(json.loads(l)) for l in f]
        return [c for c in said if c.startswith(start)]

    def says(self, *words):
        for w in words:
            self.assertIn(w, self.said)

    def config(self):
        with open(self.local, encoding="utf-8") as f:
            return f.read()

    def stops(self, *words):
        """Ended early with a cause, a next step and how to go on."""
        self.assertEqual(self.code, 1, self.said)
        self.says("Stopped: ", "What to do: ", "Then run the same command again", *words)


class WholeWay(Mac):
    def test_first_installation(self):
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        self.says("My iPhone, iOS 27.1", "Team " + TEAM + ", installed as dev.jarvis.a1b2c3d4e5", "The runner is running and has opened Jarvis.",
                  "Jarvis leads you through the rest", "both volume buttons",
                  "Signed until ", ME + " --refresh", ME + " --start")
        # Each of the long parts by its name, so that nobody waits ten minutes in front of a silent window.
        told = [self.said.index(part) for part in ("can take half an hour", "Building the core ...", "Building Jarvis ...", "Building JarvisRunner ...")]
        self.assertEqual(told, sorted(told))
        self.assertTrue(self.config().endswith("JARVIS_BUNDLE_ID = dev.jarvis.a1b2c3d4e5\nDEVELOPMENT_TEAM = " + TEAM + "\n"), self.config())
        self.assertNotIn("Somebody", self.config())
        derived = os.path.join(self.shell, "build", "iphone", "DerivedData")
        did = [c for c in self.calls() if not c.startswith(READS)]
        steps = ["bootstrap.sh", "xcodegen generate", "-scheme Jarvis -configuration Release build",
                 "-scheme JarvisRunner -configuration Release build-for-testing",
                 "xcrun devicectl device install app --device " + UDID + " " + derived + "/Build/Products/Release-iphoneos/Jarvis.app",
                 "xcrun devicectl device install app --device " + UDID + " " + derived + "/Build/Products/Release-iphoneos/JarvisRunner-Runner.app",
                 "xcrun devicectl device info processes",
                 "xcrun devicectl device process launch --device " + UDID + " --terminate-existing dev.jarvis.a1b2c3d4e5.runner.xctrunner"]
        for step in steps:
            self.assertTrue(did and step in did.pop(0), "%s is not next in %s" % (step, self.calls()))
        for build in self.calls("xcodebuild -project"):
            for part in ("platform=iOS,id=" + UDID, "-allowProvisioningUpdates", "-allowProvisioningDeviceRegistration"):
                self.assertIn(part, build)
        self.assertEqual(self.calls("codesign"), [], "a runner without test libraries keeps Xcode's signature")

    def test_the_facts_to_send_along_are_about_the_runner_just_built(self):
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        facts = shutil.copy(os.path.join(SCRIPTS, "device-facts.sh"), os.path.join(self.shell, "scripts"))
        done = subprocess.run(["/bin/bash", facts], cwd=self.root, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120, check=True,
                              env={"PATH": os.path.join(self.fake, "bin") + ":" + BASE, "HOME": self.home, "FAKE_MAC": self.fake, "TMPDIR": self.temporary})
        self.assertNotIn("not built:", done.stdout.decode())
        self.assertIn("\nJarvisRunner-Runner.app\n", done.stdout.decode())

    def test_dry_run_changes_nothing(self):
        for devices, settings in (([phone()], ONE_TEAM), ([], {}), ([phone(mode="disabled", os_version="18.5")], ONE_TEAM)):
            for arguments in ((), ("--refresh",), ("--start",), ("--through-xcode",)):
                self.scenario(devices=devices, xcode_settings=settings, rust=[])
                self.run_script("--dry-run", *arguments)
                self.assertEqual(self.code, 0, self.said)
                self.says("Nothing was changed: this was a dry run.")
                self.assertEqual([c for c in self.calls() if not c.startswith(READS)], [])
                self.assertFalse(os.path.exists(self.local))
                self.assertFalse(os.path.exists(os.path.join(self.shell, "build", "iphone", "DerivedData")))

    def test_dry_run_prints_what_the_run_does(self):
        self.run_script("--dry-run")
        shown = [l[4:] for l in self.said.splitlines() if l.startswith("  $ ")]
        self.scenario()
        self.run_script()
        for call in self.calls():
            if call.startswith(READS) or "info processes" in call or call.startswith("sleep"):
                continue
            words = call.replace("bootstrap.sh", "").split()
            self.assertTrue(any(all(w in s.replace("'", "") for w in words) for s in shown), "%s was not shown in %s" % (call, shown))

    def test_dry_run_without_phone_or_team_uses_names_for_them(self):
        self.scenario(devices=[], xcode_settings={})
        self.run_script("--dry-run")
        self.says("IPHONE-UDID", "YOURTEAMID", "dev.jarvis.yourteamid.runner.xctrunner")


class GoingOn(Mac):
    def test_nothing_changed_goes_straight_to_the_phone(self):
        self.run_script()
        self.scenario()
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        self.says("Nothing changed since the last build.")
        self.assertEqual(self.calls("xcodebuild -project"), [])
        self.assertEqual(len(self.calls("xcrun devicectl device install app")), 2)

    def test_builds_again_when_something_changed(self):
        def builds_again(why, *arguments, **changes):
            self.scenario(**changes)
            self.run_script(*arguments)
            self.assertEqual(self.code, 0, self.said)
            self.assertEqual(len(self.calls("xcodebuild -project")), 2, why)

        self.run_script()
        with open(os.path.join(self.shell, "New.swift"), "w", encoding="utf-8") as f:
            f.write("let a = 1\n")
        builds_again("a new file")
        with open(os.path.join(self.shell, "project.yml"), "a", encoding="utf-8") as f:
            f.write("# changed\n")
        builds_again("a changed file")
        builds_again("another id", "--bundle-id", "org.example.two")
        # Named, because it is not the one of the first time.
        builds_again("another iPhone", "--device", "My iPhone", devices=[phone(udid="00008150-0000000000000002")])
        builds_again("another Xcode", devices=[phone(udid="00008150-0000000000000002")], xcode="27.3")

    def test_builds_again_when_the_signature_is_running_out(self):
        self.scenario(days=0.5)
        self.run_script()
        self.scenario()
        self.run_script()
        self.assertEqual(len(self.calls("xcodebuild -project")), 2, self.said)

    def test_without_git_it_always_builds(self):
        shutil.rmtree(os.path.join(self.repo, ".git"))
        for _ in range(2):
            self.scenario()
            self.run_script()
            self.assertEqual(self.code, 0, self.said)
            self.assertEqual(len(self.calls("xcodebuild -project")), 2)

    def test_a_failed_build_is_not_taken_for_a_finished_one(self):
        self.scenario(fail={"build-for-testing": "Command line invocation:\nerror: something new"})
        self.run_script()
        self.stops("something new")
        self.scenario()
        self.run_script()
        self.assertEqual(len(self.calls("xcodebuild -project")), 2, self.said)


class ThisMac(Mac):
    def test_everything_missing_is_said_at_once_with_its_command(self):
        for tool in ("xcodegen", "cmake", "rustup", "cargo"):
            os.remove(os.path.join(self.fake, "bin", tool))
        self.scenario(sdk="", fail={"-checkFirstLaunchStatus": ""})
        self.run_script()
        self.stops("https://sh.rustup.rs | sh -s -- -y", "xcodebuild -downloadPlatform iOS", "sudo xcodebuild -runFirstLaunch")
        # What it gets by itself it neither asks for nor gets before the rest is there.
        self.assertNotIn("xcodegen", self.said)
        self.assertEqual(self.calls("xcrun devicectl") + self.calls("install-xcodegen.sh"), [])

    def test_what_needs_no_owner_it_gets_by_itself(self):
        """Each was a stop of its own: Homebrew, xcodegen, two of Rust's targets, a new Terminal window."""
        for tool in ("xcodegen", "cmake"):
            os.remove(os.path.join(self.fake, "bin", tool))
        gets = lambda: self.calls("rustup toolchain") + self.calls("install-xcodegen.sh") + self.calls("install-cmake.sh")
        cargo_home = os.path.join(self.home, ".cargo", "bin")
        os.makedirs(cargo_home)
        for tool in ("rustup", "cargo"):
            shutil.move(os.path.join(self.fake, "bin", tool), cargo_home)
        self.scenario(rust=["aarch64-apple-darwin"])
        self.run_script("--dry-run")
        self.says("rustup toolchain install", "install-xcodegen.sh", "install-cmake.sh")
        self.assertEqual(gets(), [])
        self.scenario(rust=["aarch64-apple-darwin"])
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        with open(os.path.join(self.repo, "core", "rust-toolchain.toml"), encoding="utf-8") as f:
            version = f.read().split('channel = "')[1].split('"')[0]
        self.assertEqual(self.calls("rustup toolchain"), [
            "rustup toolchain install " + version + " --profile minimal --no-self-update --target aarch64-apple-ios"])
        self.assertEqual(len(self.calls("install-xcodegen.sh")), 1)
        self.assertEqual(self.calls("install-cmake.sh"), ["install-cmake.sh " + os.path.join(self.shell, "build", "iphone", "tools")])
        self.assertEqual(len(self.calls("xcodegen generate")), 1)
        self.scenario()
        self.run_script("--refresh")
        self.assertEqual(self.code, 0, self.said)
        self.assertEqual(gets(), [], "it fetched them again")

    def test_what_cannot_be_fetched_stops(self):
        os.remove(os.path.join(self.fake, "bin", "xcodegen"))
        self.scenario(fail={"install-xcodegen.sh": "curl: (6) Could not resolve host: github.com"})
        self.run_script()
        self.stops("xcodegen", "could not be fetched", "internet connection", "brew install xcodegen", "Full log: ")
        self.add_tool("xcodegen")
        os.remove(os.path.join(self.fake, "bin", "cmake"))
        self.scenario(fail={"install-cmake.sh": "cmake-4.4.0-macos-universal.tar.gz: FAILED"})
        self.run_script()
        self.stops("cmake, which builds the engine of the model, could not be fetched", "brew install cmake", "Full log: ")
        self.assertEqual(self.calls("bootstrap.sh"), [])
        self.add_tool("cmake")
        self.scenario(rust=[], fail={"toolchain install": "error: could not download file from 'https://static.rust-lang.org/x'"})
        self.run_script()
        self.stops("could not be reached", "internet connection", "Full log: ")

    def test_no_xcode_old_xcode_no_rust(self):
        self.scenario(xcode="")
        self.run_script()
        self.stops("Xcode (free, from the App Store", "sudo xcode-select -s")
        self.scenario(xcode="16.4")
        self.run_script()
        self.stops("Xcode 26 or newer (this is Xcode 16.4)")

    def test_a_python_that_only_offers_to_install_itself(self):
        """There is a python3 on every Mac; without Apple's command line tools it does not run."""
        placeholder = os.path.join(self.fake, "bin", "python3")
        with open(placeholder, "w", encoding="utf-8") as f: # the stand-ins of this test are Python too
            f.write('#!/bin/sh\ncase "$1" in "$FAKE_MAC"/*) exec "%s" "$@" ;; esac\n'
                    'echo "xcode-select: note: No developer tools were found, requesting install."\nexit 1\n' % sys.executable)
        os.chmod(placeholder, 0o755)
        self.run_script()
        self.stops("command line tools are missing", "xcode-select --install")
        # Without Xcode that is the first thing to say.
        self.scenario(xcode="")
        self.run_script()
        self.stops("Xcode (free, from the App Store")
        self.assertNotIn("command line tools", self.said)

    def test_its_commands_can_be_pasted_anywhere(self):
        """Seven days later the owner opens a new Terminal window, which starts in the home folder."""
        self.run_script()
        self.says(ME + " --refresh")
        self.scenario()
        self.run_script("--start", "--bundle-id", "org.example.jarvis", home=os.path.join(self.root, "somewhere else"))
        command = [line for line in self.said.splitlines() if line.endswith(" --start")][0].split("run ", 1)[1]
        done = subprocess.run(["/bin/bash", "-c", command + " --help"], cwd="/", stdout=subprocess.PIPE, check=False)
        self.assertEqual(done.returncode, 0, command)
        self.assertIn("--refresh", done.stdout.decode())

    def test_starting_needs_neither_rust_nor_xcodegen(self):
        for tool in ("xcodegen", "cmake", "rustup", "cargo"):
            os.remove(os.path.join(self.fake, "bin", tool))
        self.run_script("--start", "--bundle-id", "org.example.jarvis")
        self.assertEqual(self.code, 0, self.said)

    def test_wrong_arguments(self):
        for arguments in (["--team", "abc"], ["--team"], ["--bundle-id", "jarvis"], ["--bundle-id", "a b.c"], ["--bundle-id", "a..b"], ["--nonsense"]):
            self.run_script(*arguments)
            self.assertEqual(self.code, 2, "%s: %s" % (arguments, self.said))
            self.assertEqual(self.calls("xcrun"), [])
        self.run_script("--help")
        self.assertEqual(self.code, 0)
        self.says("--refresh", "--dry-run")
        self.assertNotIn("set -euo", self.said)


class ThePhone(Mac):
    def test_states(self):
        for devices, words in (
            ([], ["no iPhone is connected", "tap Trust"]),
            ([phone(kind="iPad")], ["no iPhone is connected"]),
            ([phone(pairing="unpaired")], ["\"My iPhone\" does not trust this Mac yet", "devicectl manage pair"]),
            ([phone(tunnel="unavailable")], ["\"My iPhone\" is known to this Mac but not connected"]),
            ([phone(mode="disabled")], ["Developer Mode is off", "Settings > Privacy & Security > Developer Mode", "enter your passcode"]),
            ([phone(os_version="18.6.2")], ["Jarvis needs iOS 26 or newer; this iPhone has 18.6.2"]),
        ):
            self.scenario(devices=devices)
            self.run_script()
            self.stops(*words)
            self.assertEqual(self.calls("xcodebuild -project"), [])

    def test_an_xcode_older_than_the_iphone_is_said_and_no_reason_to_stop(self):
        self.scenario(xcode="26.6")
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        self.says("this Xcode (26) is older than the iPhone's iOS", "install Xcode 27", "Apple silicon")
        for xcode, os_version in (("27.2", "27.4"), ("27.2", "26.5"), ("27.2", None)):
            self.scenario(xcode=xcode, devices=[phone(os_version=os_version)])
            self.run_script("--dry-run")
            self.assertNotIn("older than", self.said)

    def test_more_than_one(self):
        two = [phone("Ada's \"work\"\tphone", "00008150-0000000000000001"), phone("Zoë", "00008150-0000000000000002"), phone("Old", "x", tunnel="unavailable")]
        self.scenario(devices=two)
        self.run_script()
        self.stops("more than one iPhone is connected", "Ada's \"work\" phone", "Zoë", "--device")
        for wanted in ("Zoë", "00008150-0000000000000002"):
            self.scenario(devices=two)
            self.run_script("--device", wanted)
            self.assertEqual(self.code, 0, self.said)
            self.assertEqual(len(self.calls("xcrun devicectl device install app --device 00008150-0000000000000002")), 2)
        self.scenario(devices=two)
        self.run_script("--device", "Zoe")
        self.stops("no iPhone called \"Zoe\" is connected", "\"Zoë\"")

    def test_the_iphone_of_the_first_time_is_the_one_afterwards(self):
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        mine, other = phone(), phone("Another", "00008150-00000000000000AA")
        mine["connectionProperties"]["transportType"] = "localNetwork"
        # Without its cable, next to another one that has one.
        self.scenario(devices=[other, mine])
        self.run_script("--start")
        self.assertEqual(self.code, 0, self.said)
        self.assertEqual(len(self.calls("xcrun devicectl device process launch --device " + UDID)), 1, self.said)
        self.scenario(devices=[other])
        self.run_script("--refresh")
        self.stops("the iPhone Jarvis was installed on from this Mac, \"My iPhone\", is not connected", "--device \"NAME\"")
        # Named, another one takes its place.
        self.scenario(devices=[other, mine])
        self.run_script("--device", "Another")
        self.assertEqual(self.code, 0, self.said)
        self.scenario(devices=[other, mine])
        self.run_script("--start")
        self.assertEqual(len(self.calls("xcrun devicectl device process launch --device 00008150-00000000000000AA")), 1, self.said)

    def test_an_iphone_on_the_wifi_only_when_it_is_named(self):
        near = phone("Another")
        near["connectionProperties"]["transportType"] = "localNetwork"
        self.scenario(devices=[near])
        self.run_script()
        self.stops("no iPhone is connected with a cable", "On the same Wi-Fi: \"Another\"", "--device \"NAME\"")
        self.scenario(devices=[near])
        self.run_script("--device", "Another")
        self.assertEqual(self.code, 0, self.said)

    def test_devices_without_the_expected_keys_are_passed_over(self):
        self.scenario(devices=[None, {}, {"hardwareProperties": None}, {"hardwareProperties": {"platform": "iOS", "deviceType": "iPhone"}}, phone()])
        self.run_script()
        self.assertEqual(self.code, 0, self.said)


class NewNames(Mac):
    """Xcode 27 calls the three sections of a device deprecated and writes `properties` beside them."""

    def moved(self, a_phone):
        """The same iPhone as a later Xcode may write it, without the old sections."""
        hardware, link = a_phone["hardwareProperties"], a_phone["connectionProperties"]
        return {"identifier": a_phone["identifier"], "properties": {
            # The first three and the state are known (NEW_PLACES in lib/iphone.py).
            "hardware": {"udid": hardware["udid"], "productFamily": hardware["deviceType"], "fidelity": hardware["reality"], "platform": "iOS"},
            "connection": {"state": link["tunnelState"], "pairingState": link["pairingState"], "transportType": link["transportType"]},
            # Where these stand is not known; they are looked for by name.
            "device": {"details": a_phone["deviceProperties"]},
        }}

    def test_without_the_old_names(self):
        self.scenario(devices=[self.moved(phone())])
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        self.says("My iPhone, iOS 27.1")
        self.assertEqual(len(self.calls("xcrun devicectl device install app --device " + UDID)), 2)
        for a_phone, words in ((phone(pairing="unpaired"), "does not trust this Mac yet"), (phone(mode="disabled"), "Developer Mode is off"),
                               (phone(tunnel="unavailable"), "not connected"), (phone(kind="iPad"), "no iPhone is connected")):
            shutil.rmtree(os.path.join(self.shell, "build"), ignore_errors=True)
            self.scenario(devices=[self.moved(a_phone)])
            self.run_script()
            self.stops(words)

    def test_both_names(self):
        """Simulators are in the list too; a real iPhone may come without a word that it is one."""
        simulated = phone("Simulator", "SIM")
        simulated["hardwareProperties"]["reality"] = "simulated"
        simulated, real = ({**self.moved(p), **p} for p in (simulated, phone()))
        del real["hardwareProperties"]["reality"], real["properties"]["hardware"]["fidelity"]
        self.scenario(devices=[simulated, real])
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        self.says("My iPhone, iOS 27.1")


class Clean(unittest.TestCase):
    def test_a_log_without_names_and_without_control_characters(self):
        """The owner is asked to send it, and the terminal shows its last lines."""
        home = os.path.expanduser("~")
        for said, kept in (
            ("Signing Identity: \"Apple Development: ada@example.org (QQQQQQQQQQ)\"", "Signing Identity: \"Apple Development: (name) (QQQQQQQQQQ)\""),
            ("Authority=Apple Development: Ada Lovelace (QQQQQQQQQQ)", "Authority=Apple Development: (name) (QQQQQQQQQQ)"),
            ("account \"ada.love-lace+x@mail.example.org\"", "account \"(e-mail address)\""),
            (home + "/PhoneOs/Icon-60@2x.png: note", "~/PhoneOs/Icon-60@2x.png: note"),
            ("\x1b]0;gone\x07\x1b[2Kerror:\tünchanged 日本\u202e", "]0;gone[2Kerror:\tünchanged 日本"),
        ):
            done = subprocess.run([sys.executable, "-I", os.path.join(SCRIPTS, "lib", "iphone.py"), "clean"], input=(said + "\n").encode(),
                                  stdout=subprocess.PIPE, check=True)
            self.assertEqual(done.stdout.decode(), kept + "\n")


class Layout(unittest.TestCase):
    def test_fields_without_what_they_hold(self):
        """device-facts.sh prints it, and the owner sends that along."""
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump({"info": {"jsonVersion": 5}, "result": {"devices": [phone(name="Ada's iPhone"), phone(name="Old", tunnel="unavailable")]}}, f)
        self.addCleanup(os.remove, f.name)
        said = subprocess.run([sys.executable, "-I", os.path.join(SCRIPTS, "lib", "iphone.py"), "layout", f.name],
                              stdout=subprocess.PIPE, check=True).stdout.decode()
        self.assertIn("info.jsonVersion\t5\n", said)
        self.assertIn("result.devices[].connectionProperties.tunnelState\tdisconnected, unavailable\n", said)
        self.assertIn("result.devices[].deviceProperties.name\t-\n", said)
        for private in ("Ada", UDID, "5B1E0000"):
            self.assertNotIn(private, said)


class WhoSigns(Mac):
    def profile(self, team, app_id, folder="Library/Developer/Xcode/UserData/Provisioning Profiles", name=None):
        folder = os.path.join(self.home, folder)
        os.makedirs(folder, exist_ok=True)
        path = os.path.join(folder, (name or app_id) + ".mobileprovision")
        with open(path, "wb") as f:
            f.write(b"\x30signed" + plistlib.dumps({"TeamIdentifier": [team], "TeamName": "Somebody", "ApplicationIdentifierPrefix": [team],
                                                   "ExpirationDate": datetime.datetime(2030, 1, 1),
                                                   "Entitlements": {"application-identifier": team + "." + app_id}}) + b"\x00")
        return path

    def test_nobody_yet(self):
        self.scenario(xcode_settings={})
        self.run_script()
        self.stops("it is not known who signs", "Xcode > Settings > Accounts", "open ~/PhoneOs/Shell/Jarvis.xcodeproj")
        self.assertEqual(len(self.calls("xcodegen generate")), 1, "the project the text names must be there")
        self.assertEqual(self.calls("open"), ["open " + os.path.join(self.shell, "Jarvis.xcodeproj")])
        self.assertFalse(os.path.exists(self.local))

    def test_the_id_from_the_source(self):
        with open(os.path.join(self.shell, "Config", "Jarvis.xcconfig"), "w", encoding="utf-8") as f:
            f.write("// Every target makes its id from JARVIS_BUNDLE_ID\nJARVIS_BUNDLE_ID = dev.jarvis.app\n")
        self.run_script("--bundle-id", "dev.jarvis.app")
        self.stops("dev.jarvis.app is the id in the source", ME + " --bundle-id ")
        self.assertFalse(os.path.exists(self.local))
        self.run_script()
        self.assertEqual(self.code, 0, self.said)

    def test_two_teams(self):
        both = accounts((TEAM, "Somebody (Personal Team)"), (OTHER, "Company GmbH"))
        self.scenario(xcode_settings=both)
        self.run_script()
        self.stops("more than one team", TEAM, "Somebody (Personal Team)", OTHER, "Company GmbH", "--team TEAM")
        self.scenario(xcode_settings=both)
        self.run_script("--team", OTHER)
        self.assertEqual(self.code, 0, self.said)
        self.scenario(xcode_settings=both)
        self.run_script()  # remembered
        self.assertEqual(self.code, 0, self.said)
        self.says("Team " + OTHER)

    def test_xcode_27_lists_no_accounts(self):
        """Reported for Xcode 27: the account list is empty, the profiles it made are there."""
        self.profile(TEAM, "org.example.something")
        self.profile(TEAM, "org.example.older", "Library/MobileDevice/Provisioning Profiles")
        self.scenario(xcode_settings={})
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        self.says("Team " + TEAM)

    @unittest.skipUnless(shutil.which("openssl"), "needs openssl to make a certificate")
    def test_only_a_certificate(self):
        made = subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", os.devnull, "-days", "2", "-subj",
                               "/UID=U1/CN=Apple Development: a@example.com (QQQQQQQQQQ)/OU=" + TEAM + "/O=Somebody/C=US"],
                              stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=True)
        self.scenario(xcode_settings={}, certificates=made.stdout.decode())
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        self.says("Team " + TEAM)

    def test_own_id_is_remembered_and_the_rest_of_the_file_kept(self):
        with open(self.local, "w", encoding="utf-8") as f:
            f.write("// mine\nOTHER_SETTING = 1\nJARVIS_BUNDLE_ID = org.example.old // note\nDEVELOPMENT_TEAM=" + TEAM + "\n")
        self.run_script("--bundle-id", "org.example.jarvis")
        self.assertEqual(self.code, 0, self.said)
        self.says("Until now it was installed as org.example.old")
        self.assertEqual(self.config(), "// mine\nOTHER_SETTING = 1\nJARVIS_BUNDLE_ID = org.example.jarvis\nDEVELOPMENT_TEAM = " + TEAM + "\n")
        self.scenario()
        self.run_script()
        self.says("installed as org.example.jarvis")
        self.assertNotIn("Until now", self.said)

    def test_refresh_puts_exactly_our_profiles_aside_and_builds(self):
        self.run_script()
        ours = [self.profile(TEAM, "dev.jarvis.a1b2c3d4e5" + end) for end in ("", ".runner.xctrunner", ".activity")]
        others = [self.profile(TEAM, i) for i in ("dev.jarvis.a1b2c3d4e5.evil", "dev.jarvis", "*", "org.example.something")]
        others.append(self.profile(OTHER, "dev.jarvis", name="other team"))
        self.scenario()
        self.run_script("--refresh", "--dry-run")
        self.assertTrue(all(map(os.path.exists, ours)), "a dry run moved a profile")
        self.scenario()
        self.run_script("--refresh")
        self.assertEqual(self.code, 0, self.said)
        self.assertFalse(any(map(os.path.exists, ours)))
        self.assertTrue(all(map(os.path.exists, others)))
        self.assertEqual(len(os.listdir(os.path.join(self.shell, "build", "iphone", "old-profiles"))), 3)
        self.assertEqual(len(self.calls("xcodebuild -project")), 2)
        self.assertNotIn("less than the 7 days", self.said)
        self.scenario(days=2)
        self.run_script("--refresh")
        self.says("less than the 7 days")

    def test_a_runner_with_test_libraries_inside_is_stripped_and_signed_again(self):
        self.scenario(frameworks=["XCTest.framework", "SomethingNew.framework"])
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        runner = os.path.join(self.shell, "build", "iphone", "DerivedData", "Build", "Products", "Release-iphoneos", "JarvisRunner-Runner.app")
        self.assertFalse(os.path.exists(os.path.join(runner, "Frameworks")))
        sha = hashlib.sha1(b"leaf certificate").hexdigest().upper()
        signed = self.calls("codesign --force --sign " + sha)
        self.assertEqual(len(signed), 1, self.calls("codesign"))
        self.assertIn("--preserve-metadata=identifier,entitlements", signed[0])
        calls = self.calls()
        self.assertLess(calls.index(signed[0]), next(i for i, c in enumerate(calls) if "install app" in c))


class Failures(Mac):
    """Every failure the script claims to know, with the words the tools use for it."""
    BUILD = "Command line invocation:\n    xcodebuild ...\nnote: the device was not found in the cache\n"
    KNOWN = [
        ("install app", "ERROR: Failed to install the app on the device.\n  Failed to verify code signature of x : 0xe8008024 (The provisioning profile is banned.)",
         "Apple has blocked this Apple ID for signing", "Use another Apple ID"),
        ("install app", "ERROR: Failed to install the app on the device.\n  0xe8008018 (The identity used to sign the executable is no longer valid.)",
         "the certificate that signed Jarvis is no longer valid", "--refresh"),
        ("process launch", "ERROR: The application failed to launch. (com.apple.dt.CoreDeviceError error 10002.)\n  The request was denied by service delegate "
         "(SBMainWorkspace) for reason: Security (\"Unable to launch x because it has an invalid code signature, inadequate entitlements or its profile has "
         "not been explicitly trusted by the user\").", "does not trust your Apple ID", "VPN & Device Management"),
        ("process launch", "ERROR: ... reason: Locked (\"Unable to launch x because the device was not, or could not be, unlocked\").", "the iPhone is locked", "Unlock it"),
        ("process launch", "ERROR: The developer disk image could not be mounted on this device. (error 12040)", "could not load its developer files", "online"),
        ("install app", "ERROR: Failed to install the app on the device.\n  Developer Mode is not enabled.", "Developer Mode is off", "Developer Mode"),
        ("install app", "ERROR: This device has reached the maximum number of installed apps using a free developer profile", "allows three of your own apps", "Delete one"),
        ("install app", "ERROR: The specified device was not found.", "went away", "Connect it"),
        ("-scheme Jarvis ", BUILD + "error: No Accounts: Add a new account in Accounts settings.", "not signed in to the Apple ID", "Xcode > Settings > Accounts"),
        ("-scheme Jarvis ", BUILD + "error: Failed Registering Bundle Identifier: The app identifier \"x\" cannot be registered to your development team because "
         "it is not available. Change your bundle identifier to a unique string to try again.", "belongs to another Apple account", "--bundle-id"),
        ("-scheme Jarvis ", BUILD + "error: Communication with Apple failed: Your maximum App ID limit has been reached. You may create up to 10 App IDs every 7 days.",
         "ten new app ids in seven days", "--bundle-id"),
        ("-scheme Jarvis ", BUILD + "error: Unable to find a destination matching the provided destination specifier:\n { platform:iOS, error:x is not available because it is locked }",
         "went away or is not ready", "Devices and Simulators"),
        ("-scheme Jarvis ", BUILD + "xcodebuild: error: iOS 27.2 is not installed. Please download and install the platform from Xcode > Settings > Components.",
         "no iOS platform", "-downloadPlatform iOS"),
        ("-scheme JarvisRunner ", BUILD + "/x.app: errSecInternalComponent\nCommand CodeSign failed", "did not let Xcode use your signing key", "Always Allow"),
    ]

    def test_a_locked_iphone_is_waited_for(self):
        """It was a stop: an iPhone locks itself long before the first build is done."""
        locked = next(log for _, log, cause, _ in self.KNOWN if cause == "the iPhone is locked")
        for where in ("install app", "process launch"):
            shutil.rmtree(os.path.join(self.shell, "build"), ignore_errors=True)
            self.scenario(fail_first={where: [3, locked]})
            self.run_script()
            self.assertEqual(self.code, 0, self.said)
            self.assertEqual(self.said.count("The iPhone is locked. Unlock it"), 1)
            self.says("The runner is running and has opened Jarvis.")

    def test_known(self):
        script = os.path.join(self.shell, "scripts", "install-on-iphone.sh")
        with open(script, encoding="utf-8") as f:
            text = f.read()
        with open(script, "w", encoding="utf-8") as f:
            f.write(text.replace("\nunlock_wait=1800\n", "\nunlock_wait=9\n"))
        for where, log, cause, next_step in self.KNOWN:
            with self.subTest(cause):
                shutil.rmtree(os.path.join(self.shell, "build"), ignore_errors=True)
                self.scenario(fail={where: log})
                self.run_script()
                self.stops(cause, next_step, "Full log: ")

    def test_unknown_shows_the_errors_and_the_log(self):
        self.scenario(fail={"-scheme Jarvis ": self.BUILD + "Foo.swift:1:1: error: header 'x.h' was not found\nerror: cannot find 'Bar' in scope"})
        self.run_script()
        self.stops("Xcode could not build and sign Jarvis.", "header 'x.h' was not found", "cannot find 'Bar' in scope", "device-facts.sh", "Jarvis.log")

    def test_an_apple_id_without_the_right_to_more_memory(self):
        refused = self.BUILD + ("error: Cannot create a iOS App Development provisioning profile for \"x\". Personal development teams, including "
                                "\"Somebody\", do not support the Increased Memory Limit capability.")
        self.scenario(build_needs={"JARVIS_ENTITLEMENTS=": refused})
        self.run_script()
        self.assertEqual(self.code, 0, self.said)
        self.says("the right to more memory", "3.4 GB instead of 6 GB", "The runner is running and has opened Jarvis.")
        self.assertEqual(len(self.calls("xcodebuild -project")), 3, "the app twice, the runner (which builds the app too) once")
        less = os.path.join(self.shell, "build", "iphone", TEAM + ".entitlements")
        self.assertIn("JARVIS_ENTITLEMENTS=" + less, self.calls("xcodebuild -project")[2])
        with open(less, "rb") as f:
            self.assertEqual(plistlib.load(f), {"com.apple.security.application-groups": ["group.$(JARVIS_BUNDLE_ID)"]})
        with open(self.rights, "rb") as f:
            self.assertIn(MEMORY, plistlib.load(f), "the file in the repository was changed")
        # Another build does not ask Apple for it again; another Apple ID does.
        self.scenario(build_needs={"JARVIS_ENTITLEMENTS=": refused})
        self.run_script("--refresh")
        self.assertEqual(self.code, 0, self.said)
        self.assertEqual(len(self.calls("xcodebuild -project")), 2)
        self.scenario()
        self.run_script("--team", OTHER)
        self.assertFalse(any("JARVIS_ENTITLEMENTS" in c for c in self.calls()))

    def test_an_error_about_something_else_is_not_taken_for_the_memory(self):
        self.scenario(fail={"-scheme Jarvis ": self.BUILD + "note: Increased Memory Limit is on\nerror: something else"})
        self.run_script()
        self.stops("something else")
        self.assertEqual(len(self.calls("xcodebuild -project")), 1)

    def test_core_and_project(self):
        self.scenario(fail={"bootstrap.sh": "error: could not compile `jarvis-ffi`"})
        self.run_script()
        self.stops("The Rust core could not be built.", "could not compile")
        self.scenario(fail={"xcodegen generate": "Spec validation error: x"})
        self.run_script()
        self.stops("The Xcode project could not be made.", "Spec validation error")


class Starting(Mac):
    def start(self, *answers, **changes):
        self.scenario(processes=list(answers), **changes)
        self.run_script("--start", "--bundle-id", "org.example.jarvis")

    def test_only_starts(self):
        self.start(*GOOD_START)
        self.assertEqual(self.code, 0, self.said)
        self.assertEqual(self.calls("xcodebuild -project") + self.calls("xcrun devicectl device install"), [])
        self.assertEqual(len(self.calls("xcrun devicectl device process launch --device " + UDID + " --terminate-existing org.example.jarvis.runner.xctrunner")), 1)

    def test_iphone_mirroring_takes_the_question_away(self):
        self.start(*GOOD_START)
        self.assertNotIn("Mirroring", self.said)
        mirroring = os.path.join(self.fake, "bin", "pgrep")
        with open(mirroring, "w", encoding="utf-8") as f:
            f.write('#!/bin/sh\ncase "$*" in *"iPhone Mirroring.app"*) echo 4711 ;; *) exit 1 ;; esac\n')
        os.chmod(mirroring, 0o755)
        self.start(*GOOD_START)
        self.assertEqual(self.code, 0, self.said)
        told, launched = self.said.index("iPhone Mirroring is open on this Mac. Quit it now"), self.said.index("enter it within a minute")
        self.assertLess(told, launched)

    def test_a_jarvis_that_was_running_before_does_not_count(self):
        old, both = [[60, JARVIS]], [[60, JARVIS], [70, RUNNER]]
        self.start(old, both, both, [[70, RUNNER]], [[70, RUNNER], [80, JARVIS]])
        self.assertEqual(self.code, 0, self.said)
        self.assertEqual(len(self.calls("sleep")), 4)

    def test_a_jarvis_that_stays_open_and_a_runner_that_stays_too(self):
        """A runner that has its key brings a running Jarvis to the front as it is."""
        old, both = [[60, JARVIS]], [[60, JARVIS], [70, RUNNER]]
        self.start(old, both)
        self.assertEqual(self.code, 0, self.said)
        self.says("The runner is running.", "Apps > Runner and model")
        self.assertEqual(self.calls("xcodebuild test-without-building"), [])

    def test_a_list_that_cannot_be_read_is_asked_again(self):
        self.start([], None, None, None, [[70, RUNNER]], [[70, RUNNER], [71, JARVIS]])
        self.assertEqual(self.code, 0, self.said)

    def test_a_runner_that_closes_is_started_through_xcode(self):
        for answers in ([[], [[70, RUNNER]], [[70, RUNNER]], []], [[], []]):
            os.makedirs(os.path.join(self.shell, "build", "iphone", "DerivedData", "Build", "Products", "Release-iphoneos", "JarvisRunner-Runner.app"), exist_ok=True)
            self.start(*answers)
            self.assertEqual(self.code, 0, self.said)
            self.says("The runner closed again", "Leave this window open")
            self.assertEqual(len(self.calls("xcodebuild test-without-building")), 1)

    def test_a_runner_ios_does_not_allow_to_see_the_screen(self):
        """The passcode was not entered in time, or the switch is off: the start through Xcode ends
        for the same reason, and asks for the passcode once more."""
        refused = 'Testing failed:\n\tFailed to initialize for UI testing: Error Domain=x "Timed out while enabling automation mode."'
        os.makedirs(os.path.join(self.shell, "build", "iphone", "DerivedData", "Build", "Products", "Release-iphoneos", "JarvisRunner-Runner.app"))
        for arguments, starts in (((), 2), (("--through-xcode",), 1)):
            self.scenario(processes=[[], [[70, RUNNER]], []], fail={"test-without-building": refused})
            self.run_script("--start", "--bundle-id", "org.example.jarvis", *arguments)
            self.stops("iOS did not allow the runner to see the screen and tap", "Enable UI Automation has to be on", "iPhone Mirroring")
            self.assertEqual(self.said.split("Stopped: ")[0].count("If the iPhone asks for your passcode"), starts, self.said)

    def test_without_a_build_it_cannot_go_through_xcode(self):
        self.start([], [])
        self.stops("there is no build of the runner on this Mac", "without --start")

    def test_a_runner_that_never_opens_jarvis(self):
        self.start([], [[70, RUNNER]])
        self.stops("has not opened Jarvis", "passcode", "Enable UI Automation", "--through-xcode")

    def test_the_id_must_be_known(self):
        self.scenario()
        self.run_script("--start")
        self.stops("it is not known under which id")
        self.assertEqual(self.calls("xcrun devicectl device process"), [])


def side_by_side(names, file):
    """Every test class among `names` in a process of its own, as many at once as there are
    processors. With all of them at once a Mac with four took more than a script's time limit
    for a start that takes six seconds alone."""
    classes = [n for n, c in sorted(names.items()) if isinstance(c, type) and unittest.defaultTestLoader.getTestCaseNames(c)]

    def run(name):
        return subprocess.run([sys.executable, os.path.abspath(file), name], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False)

    failed = False
    with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool:
        for name, done in zip(classes, pool.map(run, classes)):
            said = done.stdout.decode("utf-8", "replace")
            failed = failed or done.returncode != 0
            print("%s: %s" % (name, said if done.returncode else said.strip().splitlines()[-3]), flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    if len(sys.argv) > 1:
        unittest.main()
    sys.exit(side_by_side(globals(), __file__))
