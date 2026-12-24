#!/usr/bin/env python3
"""What Xcode 26.6 really puts into the runner's app, given to device-build.sh:

    python3 Shell/scripts/tests/test_breakit_device_build.py

`expectedFailure` marks a fault that is still there; the test's text says what is wrong.
"""
import os
import shutil
import sys
import unittest

sys.dont_write_bytecode = True  # no __pycache__ next to the tests
import test_device_build as base

# After the stand-in for xcodebuild: the debug symbols of the test bundle. The iPhone build of
# CI on Xcode 26.6 (run 51668506525) ran "GenerateDSYMFile …/PlugIns/JarvisRunner.xctest.dSYM"
# although project.yml had DEBUG_INFORMATION_FORMAT = dwarf for the runner by then.
XCODEBUILD = r'''#!/bin/sh
"%s" "$@" || exit $?
runner="$(find "$FAKE/Shell/build" -type d -name JarvisRunner.xctest 2>/dev/null | head -n 1)"
if [ -n "$runner" ]; then
  mkdir -p "$runner.dSYM/Contents/Resources/DWARF"
  cp "$runner/JarvisRunner" "$runner.dSYM/Contents/Resources/DWARF/"
  cp "$runner/Info.plist" "$runner.dSYM/Contents/"
fi
'''


class DebugSymbols(base.DeviceBuild):
    def setUp(self):
        super().setUp()
        real = os.path.join(self.root, "bin", "xcodebuild")
        stand_in = os.path.join(self.root, "stand-in-xcodebuild")
        shutil.move(real, stand_in)
        with open(real, "w", encoding="utf-8") as f:
            f.write(XCODEBUILD % stand_in)
        os.chmod(real, 0o755)

    @unittest.expectedFailure
    def test_the_packages_are_in_order_with_what_xcode_really_writes(self):
        """The symbols stay in the runner's package, the check refuses it, and the script ends with
        an error: no iPhone build of CI can be green."""
        self.assertEqual(self.build(), 0, self.said)


# The other file's tests run there.
for name in [n for n in dir(base.DeviceBuild) if n.startswith("test_")]:
    setattr(DebugSymbols, name, None)


if __name__ == "__main__":
    unittest.main(verbosity=1 if "-v" not in sys.argv else 2)
