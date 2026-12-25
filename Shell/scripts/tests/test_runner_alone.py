#!/usr/bin/env python3
"""scripts/runner-alone-sim.sh against a stand-in for the simulator: this file itself, under the
names of the Mac tools the script calls. What it knows of a real one comes from CI: with Xcode 27
a runner that nobody told where Apple's test libraries are ends before `simctl launch` returns.

    python3 Shell/scripts/tests/test_runner_alone.py
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

UDID = "8032D466-0CD8-413E-84DF-4E303703E126"
PLATFORM = "/Applications/Xcode_27.2.app/Contents/Developer/Platforms/iPhoneSimulator.platform"
RUNNER, JARVIS = "dev.jarvis.app.runner.xctrunner", "dev.jarvis.app"
NO_LIBRARY = "Library not loaded: @rpath/XCTest.framework/XCTest"


# ---------------------------------------------------------------- the stand-in
class Simulator:
    """Its state is a file: which programs run, and what the runner has said."""

    def __init__(self, folder):
        self.path = os.path.join(folder, "state.json")
        with open(self.path, encoding="utf-8") as f:
            self.__dict__.update(json.load(f))

    def keep(self):
        state = {k: v for k, v in self.__dict__.items() if k != "path"}
        with open(self.path, "w", encoding="utf-8") as f:
            json.dump(state, f)

    def start(self, name):
        self.last += 1
        self.running[name] = self.last

    def launch(self, app):
        if app != RUNNER:
            sys.exit("only the runner is started from outside")
        if app in self.running:
            self.said.append("JarvisRunner: its screen is in front")
            if self.restarts:
                self.start(JARVIS)
            return
        folders = os.environ.get("SIMCTL_CHILD_DYLD_FRAMEWORK_PATH", "").split(":")
        if PLATFORM + "/Developer/Library/Frameworks" not in folders or self.dies:
            reports = os.path.join(os.environ["HOME"], "Library/Logs/DiagnosticReports")
            os.makedirs(reports, exist_ok=True)
            end = {"namespace": "DYLD", "indicator": "Library missing", "reasons": [NO_LIBRARY]}
            with open(os.path.join(reports, "JarvisRunner-Runner-1.ips"), "w", encoding="utf-8") as f:
                f.write('{"app_name":"JarvisRunner-Runner"}\n' + json.dumps({"termination": end}, indent=1))
            sys.exit("Application launch for '%s' did not return a process handle nor launch error." % app)
        self.start(RUNNER)
        self.start(JARVIS)
        self.said.append("JarvisRunner: authenticated")


def tool(name, args, folder):
    state = Simulator(folder)
    if name == "uname":
        print("Darwin")
    elif name == "plutil":
        print(JARVIS if "/Jarvis.app/" in args[-1] else RUNNER)
    elif name == "pgrep":
        for app, program in ((RUNNER, "JarvisRunner-Runner.app"), (JARVIS, "/Jarvis.app")):
            if program in args[-1] and app in state.running:
                print(state.running[app])
    elif name == "xcrun" and args[0] == "--sdk":
        print(PLATFORM)
    elif name == "xcrun" and args[:3] == ["simctl", "list", "devices"]:
        print("== Devices ==\n-- iOS 27.2 --\n    iPhone 18 Pro Max (%s) (Booted)" % UDID)
    elif name == "xcrun" and args[1] == "launch":
        try:
            state.launch(args[-1])
        finally:
            state.keep()
    elif name == "xcrun" and args[1] == "terminate":
        state.running.pop(args[-1], None)
        state.keep()
    elif name == "xcrun" and args[1] == "spawn":
        print("\n".join(state.said))


# ---------------------------------------------------------------- the tests
class RunnerAlone(unittest.TestCase):
    def setUp(self):
        self.top = tempfile.mkdtemp(prefix="jarvis-alone-")
        self.addCleanup(shutil.rmtree, self.top)
        scripts = os.path.join(self.top, "Shell/scripts")
        self.tools, self.out = os.path.join(self.top, "tools"), os.path.join(self.top, "out")
        products = os.path.join(self.top, "Shell/build/DerivedData/Build/Products/Debug-iphonesimulator")
        for folder in (scripts, self.tools, products + "/Jarvis.app", products + "/JarvisRunner-Runner.app"):
            os.makedirs(folder)
        here = os.path.dirname(os.path.abspath(__file__))
        self.script = shutil.copy2(os.path.join(here, "../runner-alone-sim.sh"), scripts)
        for name in ("uname", "plutil", "pgrep", "xcrun", "sleep"):
            path = os.path.join(self.tools, name)
            with open(path, "w", encoding="utf-8") as f:
                f.write(f'#!/bin/sh\nexec "{sys.executable}" "{os.path.abspath(__file__)}" --as {name} "{self.top}" "$@"\n')
            os.chmod(path, 0o755)

    def run_script(self, **state):
        with open(os.path.join(self.top, "state.json"), "w", encoding="utf-8") as f:
            json.dump(dict({"running": {}, "said": [], "last": 100, "dies": False, "restarts": False}, **state), f)
        done = subprocess.run([self.script, "--out", self.out], text=True, timeout=120,
                              env=dict(os.environ, HOME=self.top, PATH=self.tools + os.pathsep + os.environ["PATH"]),
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        return done.returncode, done.stdout

    def test_the_runner_finds_the_libraries_of_an_xcode_that_no_longer_copies_them(self):
        code, said = self.run_script()
        self.assertEqual(code, 0, said)
        self.assertIn("a second start changed nothing", said)
        self.assertIn("done; pictures", said)

    def test_a_runner_that_ends_at_once_says_why(self):
        code, said = self.run_script(dies=True)
        self.assertNotEqual(code, 0)
        self.assertIn("the runner did not start", said)
        self.assertIn(NO_LIBRARY, said)
        self.assertIn("JarvisRunner-Runner-1.ips", os.listdir(self.out))

    def test_a_second_start_that_starts_jarvis_again_is_noticed(self):
        code, said = self.run_script(restarts=True)
        self.assertNotEqual(code, 0)
        self.assertIn("the second start restarted Jarvis", said)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--as"]:
        tool(sys.argv[2], sys.argv[4:], sys.argv[3])
    else:
        unittest.main()
