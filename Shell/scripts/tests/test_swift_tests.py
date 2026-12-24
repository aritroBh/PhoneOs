#!/usr/bin/env python3
"""scripts/swift-tests.py with a pretended `swift`, so that no package is built: every test the
package lists runs once, whatever the build system calls the test program."""
import os
import subprocess
import sys
import tempfile
import unittest

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "swift-tests.py")
TESTS = ["Kit.LockTests/opens()", "Kit.LockTests/closes()", "Kit.DoorTests/turns()"]

# Lists three tests, names a build folder, and runs what --filter takes. Every run is written down.
SWIFT = """#!/usr/bin/env python3
import os, re, sys
here = os.path.dirname(os.path.abspath(sys.argv[0]))
tests = %r
words = sys.argv[1:]
if words[:2] == ["test", "list"]:
    print("\\n".join(tests))
elif words[:1] == ["build"]:
    print(os.path.join(here, "products"))
else:
    ran = [t for t in tests if re.search(words[words.index("--filter") + 1], t)]
    with open(os.path.join(here, "ran"), "a") as file:
        file.writelines(os.path.basename(sys.argv[0]) + " " + t + "\\n" for t in ran)
    print(f"Test run with {len(ran)} tests in 1 suite passed after 0.001 seconds.")
""" % (TESTS,)


class SwiftTests(unittest.TestCase):
    def run_with(self, program):
        """Runs the script in a package whose test program is called `program`; what ran, by whom."""
        with tempfile.TemporaryDirectory() as folder:
            os.mkdir(os.path.join(folder, "products"))
            for name in ("swift", *([f"products/{program}"] if program else [])):
                path = os.path.join(folder, name)
                with open(path, "w", encoding="utf-8") as file:
                    file.write(SWIFT.replace("here = os.path.dirname(os.path.abspath(sys.argv[0]))", f"here = {folder!r}"))
                os.chmod(path, 0o755)
            done = subprocess.run([sys.executable, "-I", SCRIPT, "--group", "2"], capture_output=True, text=True,
                                  cwd=folder, env={**os.environ, "PATH": folder + os.pathsep + os.environ["PATH"]})
            with open(os.path.join(folder, "ran"), encoding="utf-8") as file:
                ran = [line.split(" ", 1) for line in file.read().splitlines()]
            return done, {who for who, _ in ran}, sorted(test for _, test in ran)

    def test_every_test_runs_once(self):
        done, _, ran = self.run_with("KitPackageTests.xctest")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertEqual(ran, sorted(TESTS))

    @unittest.skipUnless(sys.platform == "linux", "only there the program is run without SwiftPM around it")
    def test_the_program_itself_runs_where_it_is_found(self):
        self.assertEqual(self.run_with("KitPackageTests.xctest")[1], {"KitPackageTests.xctest"})

    def test_another_name_of_the_program(self):
        """Swift 6.4 on the build machine: no KitPackageTests.xctest in the folder."""
        done, who, ran = self.run_with(None)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertEqual((who, ran), ({"swift"}, sorted(TESTS)))


if __name__ == "__main__":
    unittest.main()
