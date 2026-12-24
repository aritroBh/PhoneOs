#!/usr/bin/env python3
"""Checks the two unsigned packages of device-build.sh before anybody tries them on an iPhone:

    check-packages.py --id JARVIS_BUNDLE_ID --project project.yml Jarvis-unsigned.ipa JarvisRunner-unsigned.ipa

For each package: one app in Payload/, its bundle id, its program there and executable, every
program inside built for a real iPhone (arm64, never the simulator), and no signature left from
the build, which could confuse the tool that signs it. For the app: the id it was built with is
written in it, and every extension of project.yml is inside. For the runner: the test bundle is
inside, no copy of Apple's test libraries is, and it looks for them where the iPhone keeps its
own (the developer disk image); that is the form that starts without Xcode.

Prints one line per package and one per problem; the exit status is 1 when there is a problem.
It reads the files itself, so it runs on Linux too. No other tool is needed.
"""
import argparse
import os
import plistlib
import re
import struct
import sys
import zipfile

ARM64 = 0x0100000C
PLATFORMS = {1: "macOS", 2: "iOS", 3: "tvOS", 4: "watchOS", 6: "Mac Catalyst", 7: "iOS simulator", 11: "visionOS"}
IOS = 2
LC_REQ_DYLD = 0x80000000
LC_CODE_SIGNATURE, LC_VERSION_MIN_IPHONEOS, LC_BUILD_VERSION = 0x1D, 0x25, 0x32
LC_DYLIBS = (0xC, 0x18 | LC_REQ_DYLD, 0x1F | LC_REQ_DYLD, 0x20)  # needed, weak, re-exported, lazy
LC_RPATH = 0x1C | LC_REQ_DYLD
MH_MAGIC_64 = b"\xcf\xfa\xed\xfe"
FAT = {b"\xca\xfe\xba\xbe": (">5I", 20), b"\xca\xfe\xba\xbf": (">2I3Q", 32)}

# The key both bundles carry the built id in (JarvisBundleFacts.builtIdKey, JarvisKit).
BUILT_ID = "JarvisBuiltBundleId"
# Where an iPhone with a mounted developer disk image has Apple's test libraries.
PHONE_FOLDERS = ("/System/Developer/Library/Frameworks", "/System/Developer/Library/PrivateFrameworks", "/System/Developer/usr/lib")


class Program:
    """One architecture of a Mach-O file."""

    def __init__(self, data):
        self.cpu, _, _, count, size, _, _ = struct.unpack_from("<7I", data, 4)
        self.platforms, self.signed, self.libraries, self.rpaths = [], False, [], []
        at, end = 32, 32 + size
        for _ in range(count):
            command, length = struct.unpack_from("<2I", data, at)
            if length < 8 or at + length > end:
                raise ValueError("a load command goes past its end")
            if command == LC_BUILD_VERSION:
                self.platforms.append(struct.unpack_from("<I", data, at + 8)[0])
            elif command == LC_VERSION_MIN_IPHONEOS:
                self.platforms.append(IOS)
            elif command == LC_CODE_SIGNATURE:
                self.signed = True
            elif command in LC_DYLIBS or command == LC_RPATH:
                start = at + struct.unpack_from("<I", data, at + 8)[0]
                text = data[start:at + length].split(b"\0")[0].decode("utf-8", "replace")
                (self.rpaths if command == LC_RPATH else self.libraries).append(text)
            at += length


def programs(data):
    """The architectures in `data`; none when it is not a program or library at all."""
    magic = data[:4]
    if magic == MH_MAGIC_64:
        return [Program(data)]
    if magic in FAT:
        layout, step = FAT[magic]
        count = struct.unpack_from(">I", data, 4)[0]
        parts = [struct.unpack_from(layout, data, 8 + i * step) for i in range(count)]
        return [Program(data[offset:offset + size]) for _, _, offset, size, _ in parts]
    return []


def extensions(project):
    """The endings of the app extensions' ids in project.yml (`.activity`), by a line reader: a
    target is a key with two spaces in front of it, under `targets:`."""
    found, inside, kind = [], False, ""
    with open(project, encoding="utf-8") as f:
        for text in f:
            if re.match(r"\s*(#|$)", text):
                continue
            if not text.startswith(" "):
                inside = text.startswith("targets:")
            elif inside and re.match(r"  \S.*:\s*$", text):
                kind = ""
            elif inside:
                key = re.match(r"\s+(type|PRODUCT_BUNDLE_IDENTIFIER):\s*\"?([^\"#\s]+)", text)
                if key and key.group(1) == "type":
                    kind = key.group(2)
                elif key and kind == "app-extension":
                    found.append(key.group(2).replace("$(JARVIS_BUNDLE_ID)", ""))
    return found


class Package:
    def __init__(self, path):
        self.path, self.problems = path, []
        self.zip = zipfile.ZipFile(path)
        self.names = [n for n in self.zip.namelist() if not n.endswith("/")]
        apps = sorted({m.group(1) for m in (re.match(r"(Payload/[^/]+\.app)/", n) for n in self.names) if m})
        self.app = apps[0] if len(apps) == 1 else None
        if self.app is None:
            self.bad("there must be one app in Payload/, found %d" % len(apps))
        for name in self.names:
            if not name.startswith("Payload/"):
                self.bad("%s is outside Payload/" % name)
            if "/_CodeSignature/" in name or name.endswith("/embedded.mobileprovision"):
                self.bad("a signature was left: %s" % name)
        self.found = {}
        for name in self.names:
            data = self.zip.read(name)
            if data[:4] != MH_MAGIC_64 and data[:4] not in FAT:
                continue
            try:
                self.found[name] = programs(data)
            except (struct.error, ValueError) as error:
                self.bad("%s cannot be read as a program: %s" % (name, error))
        for name, parts in self.found.items():
            for p in parts:
                if p.cpu != ARM64:
                    self.bad("%s has an architecture that is not arm64 (cpu 0x%x)" % (name, p.cpu))
                if p.platforms != [IOS]:
                    self.bad("%s is built for %s, not for an iPhone" % (name, " and ".join(PLATFORMS.get(i, str(i)) for i in p.platforms) or "no named system"))
                if p.signed:
                    self.bad("%s still has a signature inside" % name)
            if len(parts) != 1:
                self.bad("%s has %d architectures instead of one" % (name, len(parts)))

    def bad(self, text):
        self.problems.append(text)

    def info(self, folder):
        try:
            return plistlib.loads(self.zip.read(folder + "/Info.plist"))
        except (KeyError, ValueError, plistlib.InvalidFileException):
            self.bad("%s has no readable Info.plist" % folder)
            return {}

    def bundle(self, folder, expected_id):
        """A bundle with the expected id whose program is there. Returns its Info.plist."""
        info = self.info(folder)
        if info and info.get("CFBundleIdentifier") != expected_id:
            self.bad("%s has the id %s, expected %s" % (folder, info.get("CFBundleIdentifier"), expected_id))
        program = "%s/%s" % (folder, info.get("CFBundleExecutable"))
        if info and program not in self.found:
            self.bad("%s names a program that is not there: %s" % (folder, info.get("CFBundleExecutable")))
        elif info and folder == self.app and not (self.zip.getinfo(program).external_attr >> 16) & 0o100:
            self.bad("%s is not executable" % program)
        return info

    def built_id(self, folder, info, expected):
        if info.get(BUILT_ID) != expected:
            self.bad("%s says it was built as %s, expected %s: app and runner would not find each other" % (folder, info.get(BUILT_ID), expected))

    def inside(self, ending):
        """The bundles in the app's PlugIns folder with this file ending."""
        pattern = re.compile(re.escape(self.app) + r"/PlugIns/[^/]+" + re.escape(ending) + "(?=/)")
        return sorted({m.group(0) for m in map(pattern.match, self.names) if m})


def check_app(package, app_id, endings):
    info = package.bundle(package.app, app_id)
    if info:
        package.built_id(package.app, info, app_id)
    ids = []
    for folder in package.inside(".appex"):
        ids.append(package.info(folder).get("CFBundleIdentifier"))
        package.bundle(folder, ids[-1])
        if not str(ids[-1]).startswith(app_id + "."):
            package.bad("%s has the id %s; an extension's id must continue the app's" % (folder, ids[-1]))
    for ending in endings:
        if app_id + ending not in ids:
            package.bad("the extension %s%s is not inside the app" % (app_id, ending))


def check_runner(package, app_id):
    package.bundle(package.app, app_id + ".runner.xctrunner")
    bundles = package.inside(".xctest")
    if len(bundles) != 1:
        package.bad("the runner must hold one test bundle, found %d" % len(bundles))
        return
    info = package.bundle(bundles[0], app_id + ".runner")
    if info:
        package.built_id(bundles[0], info, app_id)
    own = sorted({n[len(package.app) + 1:].split("/")[1] for n in package.names if n.startswith(package.app + "/Frameworks/")})
    if own:
        package.bad("the runner carries its own libraries (%s); with them inside, only Xcode can start it" % ", ".join(own))
    for part in package.found.get("%s/%s" % (bundles[0], info.get("CFBundleExecutable")), []):
        # Libraries by a search path are the phone's own here: it must look where the phone has them.
        if any(l.startswith("@rpath/") for l in part.libraries):
            for folder in PHONE_FOLDERS:
                if folder not in part.rpaths:
                    package.bad("the test bundle does not look for libraries in %s" % folder)


def main():
    parser = argparse.ArgumentParser(description="Checks the unsigned packages of Jarvis and its runner.")
    parser.add_argument("--id", required=True, help="JARVIS_BUNDLE_ID they were built with")
    parser.add_argument("--project", required=True, help="Shell/project.yml, for the list of extensions")
    parser.add_argument("app")
    parser.add_argument("runner")
    options = parser.parse_args()
    endings, failed = extensions(options.project), False
    for path, check in ((options.app, lambda p: check_app(p, options.id, endings)), (options.runner, lambda p: check_runner(p, options.id))):
        try:
            package = Package(path)
        except (OSError, zipfile.BadZipFile) as error:
            print("%s: %s" % (path, error))
            failed = True
            continue
        if package.app:
            check(package)
        print("%s: %.1f MB, %d programs, %s" % (os.path.basename(path), os.path.getsize(path) / 1e6, len(package.found),
                                                "ok" if not package.problems else "%d problems" % len(package.problems)))
        for problem in package.problems:
            print("  - " + problem)
        failed = failed or bool(package.problems)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
