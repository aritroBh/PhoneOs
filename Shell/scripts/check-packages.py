#!/usr/bin/env python3
"""Checks the two unsigned packages of device-build.sh before anybody tries them on an iPhone:

    check-packages.py --id JARVIS_BUNDLE_ID --project project.yml Jarvis-unsigned.ipa JarvisRunner-unsigned.ipa

For each package: one app in Payload/, its bundle id, its program there and executable, every
program inside built for a real iPhone (arm64, never the simulator), nothing in it that is only
for debugging, and an ad hoc signature: one without a certificate, made by device-build.sh and
not left over from Xcode. It carries the entitlements of the target (App/NAME/NAME.entitlements),
no more and no less: a sideloading tool gives an app only what its program asks for. For the app:
the id it was built with is written in it, and every extension of project.yml is inside. For the
runner: the test bundle is inside, with an id that continues the runner's, no copy of Apple's
test libraries is, and it looks for them where the iPhone keeps its own (the developer disk
image); that is the form that starts without Xcode. For both: every other library a program
needs is there, and the oldest iOS it runs on is not newer than docs/INSTALL.md promises.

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
from xml.parsers.expat import ExpatError

ARM64 = 0x0100000C
PLATFORMS = {1: "macOS", 2: "iOS", 3: "tvOS", 4: "watchOS", 6: "Mac Catalyst", 7: "iOS simulator", 11: "visionOS"}
IOS = 2
LC_REQ_DYLD = 0x80000000
LC_CODE_SIGNATURE, LC_VERSION_MIN_IPHONEOS, LC_BUILD_VERSION = 0x1D, 0x25, 0x32
LC_DYLIBS = (0xC, 0x1F | LC_REQ_DYLD, 0x20)  # needed, re-exported, lazy; a weak one (0x18) may be missing
LC_RPATH = 0x1C | LC_REQ_DYLD
# The parts of a code signature (Apple's cs_blobs.h).
SIGNATURE, CODE_DIRECTORY, ENTITLEMENTS, CERTIFICATES = 0xFADE0CC0, 0xFADE0C02, 0xFADE7171, 0xFADE0B01
AD_HOC = 0x2
MH_MAGIC_64 = b"\xcf\xfa\xed\xfe"
FAT = {b"\xca\xfe\xba\xbe": (">5I", 20), b"\xca\xfe\xba\xbf": (">2I3Q", 32)}

# The key both bundles carry the built id in (JarvisBundleFacts.builtIdKey, JarvisKit).
BUILT_ID = "JarvisBuiltBundleId"
# Stands for the team in an entitlement until the tool that signs puts its own in (device-build.sh).
NO_TEAM = "AAAAAAAAAA."
# Apple's test libraries on an iPhone with a mounted developer disk image, by folder
# (device-facts.sh lists them; this is the image of Xcode 26.6).
PHONE_LIBRARIES = {
    "/System/Developer/Library/Frameworks": ("Testing.framework", "XCTest.framework", "XCUIAutomation.framework"),
    "/System/Developer/Library/PrivateFrameworks": ("ResultDataPublisher.framework", "XCTAutomationSupport.framework", "XCTestCore.framework",
                                                    "XCTestSupport.framework", "XCUnit.framework"),
    "/System/Developer/usr/lib": ("libXCTestSwiftSupport.dylib", "libXCTestBundleInject.dylib", "lib_TestingInterop.dylib"),
}
# "An iPhone with iOS 26 or newer" (docs/INSTALL.md).
OLDEST_IOS = (26, 0)


class Program:
    """One architecture of a Mach-O file."""

    def __init__(self, data):
        self.cpu, _, _, count, size, _, _ = struct.unpack_from("<7I", data, 4)
        self.platforms, self.libraries, self.rpaths = [], [], []
        # None: no signature at all. Else whether it is ad hoc, and what it asks for.
        self.ad_hoc, self.entitlements = None, {}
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
                offset, size = struct.unpack_from("<2I", data, at + 8)
                self.read_signature(data[offset:offset + size])
            elif command in LC_DYLIBS or command == LC_RPATH:
                start = at + struct.unpack_from("<I", data, at + 8)[0]
                text = data[start:at + length].split(b"\0")[0].decode("utf-8", "replace")
                (self.rpaths if command == LC_RPATH else self.libraries).append(text)
            at += length

    def read_signature(self, data):
        magic, _, count = struct.unpack_from(">3I", data)
        if magic != SIGNATURE:
            raise ValueError("a signature of an unknown form")
        self.ad_hoc = False
        certificates = b""
        for i in range(count):
            offset = struct.unpack_from(">2I", data, 12 + i * 8)[1]
            magic, length = struct.unpack_from(">2I", data, offset)
            if magic == CODE_DIRECTORY:
                self.ad_hoc = bool(struct.unpack_from(">I", data, offset + 12)[0] & AD_HOC)
            elif magic == ENTITLEMENTS:
                self.entitlements = plistlib.loads(data[offset + 8:offset + length])
            elif magic == CERTIFICATES:
                certificates = data[offset + 8:offset + length]
        self.ad_hoc = self.ad_hoc and not certificates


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


def entitlements(project, target, app_id):
    """What a target asks for: App/TARGET/TARGET.entitlements next to project.yml, with the build
    settings in it filled in as device-build.sh does; nothing when there is no such file."""
    path = os.path.join(os.path.dirname(os.path.abspath(project)), "App", target, target + ".entitlements")
    if not os.path.exists(path):
        return {}
    with open(path, encoding="utf-8") as f:
        text = f.read().replace("$(JARVIS_BUNDLE_ID)", app_id).replace("$(AppIdentifierPrefix)", NO_TEAM)
    return plistlib.loads(text.encode("utf-8"))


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
            if name.endswith("/embedded.mobileprovision"):
                self.bad("a signature was left: %s" % name)
            if re.match(r"Payload/[^/]+\.app/Extensions/", name):
                self.bad("iloader and SideStore refuse an app with an Extensions folder (PlugIns is fine): %s" % name)
            if ".dSYM/" in name:
                self.bad("debug symbols were left, which a signing tool takes for an extension: %s" % name)
        self.found = {}
        for name in self.names:
            data = self.zip.read(name)
            if data[:4] != MH_MAGIC_64 and data[:4] not in FAT:
                continue
            try:
                self.found[name] = programs(data)
            except (struct.error, ValueError, ExpatError) as error:
                self.bad("%s cannot be read as a program: %s" % (name, error))
        for name, parts in self.found.items():
            for p in parts:
                if p.cpu != ARM64:
                    self.bad("%s has an architecture that is not arm64 (cpu 0x%x)" % (name, p.cpu))
                if p.platforms != [IOS]:
                    self.bad("%s is built for %s, not for an iPhone" % (name, " and ".join(PLATFORMS.get(i, str(i)) for i in p.platforms) or "no named system"))
                if p.ad_hoc is None:
                    self.bad("%s has no signature; it has to be ad hoc signed" % name)
                elif not p.ad_hoc:
                    self.bad("%s still has a signature of Xcode's inside" % name)
            if len(parts) != 1:
                self.bad("%s has %d architectures instead of one" % (name, len(parts)))

    def bad(self, text):
        self.problems.append(text)

    def info(self, folder):
        try:
            return plistlib.loads(self.zip.read(folder + "/Info.plist"))
        except (KeyError, ValueError, ExpatError):
            self.bad("%s has no readable Info.plist" % folder)
            return {}

    def bundle(self, folder, expected_id):
        """A bundle with the expected id whose program is there. Returns its Info.plist."""
        info = self.info(folder)
        if info and info.get("CFBundleIdentifier") != expected_id:
            self.bad("%s has the id %s, expected %s" % (folder, info.get("CFBundleIdentifier"), expected_id))
        needs = [int(n) for n in re.findall(r"\d+", str(info.get("MinimumOSVersion", "0")))]
        if tuple(needs) > OLDEST_IOS + (0,) * (len(needs) - 2):
            self.bad("%s needs iOS %s or newer; the guide promises %d" % (folder, info.get("MinimumOSVersion"), OLDEST_IOS[0]))
        program = "%s/%s" % (folder, info.get("CFBundleExecutable"))
        if info and program not in self.found:
            self.bad("%s names a program that is not there: %s" % (folder, info.get("CFBundleExecutable")))
        elif info and folder == self.app and not (self.zip.getinfo(program).external_attr >> 16) & 0o100:
            self.bad("%s is not executable" % program)
        return info

    def asks_for(self, folder, info, expected):
        """The program of the bundle asks for exactly these entitlements."""
        for part in self.found.get("%s/%s" % (folder, info.get("CFBundleExecutable")), []):
            if part.ad_hoc and part.entitlements != expected:
                self.bad("%s asks for %s, expected %s" % (folder, part.entitlements or "nothing", expected or "nothing"))

    def libraries(self):
        """Every program finds what it asks for: in the package or, Apple's test libraries, on the
        iPhone."""
        for program, parts in self.found.items():
            # @executable_path: for an app extension its own program, else the app's.
            appex = re.match(r"(.*?\.appex)/", program)
            places = {"@loader_path": os.path.dirname(program), "@executable_path": appex.group(1) if appex else self.app}
            searched = {r for p in parts for r in p.rpaths}
            on_phone = set()
            for library in sorted({l for p in parts for l in p.libraries if l.startswith("@")}):
                start, _, rest = library.partition("/")
                there = [folder for folder, names in PHONE_LIBRARIES.items() if rest.split("/")[0] in names]
                if there and start == "@rpath":
                    # In the test bundle not only the folders of those it names: they need each other.
                    on_phone.update(PHONE_LIBRARIES if ".xctest/" in program else there)
                    continue
                files = []
                for path in searched if start == "@rpath" else [start]:
                    place, _, more = path.partition("/")
                    files.append(os.path.normpath("/".join((places.get(place, place), more, rest))))
                if not any(f in self.names for f in files):
                    self.bad("%s needs %s, which is in none of the folders it looks in" % (program, rest))
            for folder in sorted(on_phone - searched):
                self.bad("%s does not look for libraries in %s, where the iPhone has its own" % (program, folder))

    def built_id(self, folder, info, expected):
        if info.get(BUILT_ID) != expected:
            self.bad("%s says it was built as %s, expected %s: app and runner would not find each other" % (folder, info.get(BUILT_ID), expected))

    def inside(self, ending):
        """The bundles in the app's PlugIns folder with this file ending."""
        pattern = re.compile(re.escape(self.app) + r"/PlugIns/[^/]+" + re.escape(ending) + "(?=/)")
        return sorted({m.group(0) for m in map(pattern.match, self.names) if m})


def check_app(package, app_id, project):
    info = package.bundle(package.app, app_id)
    if info:
        package.built_id(package.app, info, app_id)
        package.asks_for(package.app, info, entitlements(project, "Jarvis", app_id))
    ids = []
    for folder in package.inside(".appex"):
        ids.append(package.info(folder).get("CFBundleIdentifier"))
        info = package.bundle(folder, ids[-1])
        package.asks_for(folder, info, entitlements(project, os.path.basename(folder)[:-len(".appex")], app_id))
        if not str(ids[-1]).startswith(app_id + "."):
            package.bad("%s has the id %s; an extension's id must continue the app's" % (folder, ids[-1]))
    for ending in extensions(project):
        if app_id + ending not in ids:
            package.bad("the extension %s%s is not inside the app" % (app_id, ending))


def check_runner(package, app_id, project):
    runner_id = app_id + ".runner.xctrunner"
    package.asks_for(package.app, package.bundle(package.app, runner_id), entitlements(project, "JarvisRunner", app_id))
    bundles = package.inside(".xctest")
    if len(bundles) != 1:
        package.bad("the runner must hold one test bundle, found %d" % len(bundles))
        return
    info = package.bundle(bundles[0], runner_id + ".tests")
    if info:
        package.built_id(bundles[0], info, app_id)
    # Next to the runner's program Xcode puts nothing but Apple's test libraries; next to the test
    # bundle, where it looks first, they must not be either.
    apples = sum(PHONE_LIBRARIES.values(), ())
    own = {n[len(package.app) + 1:].split("/")[1] for n in package.names if n.startswith(package.app + "/Frameworks/")}
    own |= {part for n in package.names for part in n.split("/") if part in apples}
    if own:
        package.bad("the runner carries its own libraries (%s); with them inside, only Xcode can start it" % ", ".join(sorted(own)))


def main():
    parser = argparse.ArgumentParser(description="Checks the unsigned packages of Jarvis and its runner.")
    parser.add_argument("--id", required=True, help="JARVIS_BUNDLE_ID they were built with")
    parser.add_argument("--project", required=True, help="Shell/project.yml, for the list of extensions")
    parser.add_argument("app")
    parser.add_argument("runner")
    options = parser.parse_args()
    failed = False
    for path, check in ((options.app, check_app), (options.runner, check_runner)):
        try:
            package = Package(path)
        except (OSError, zipfile.BadZipFile) as error:
            print("%s: %s" % (path, error))
            failed = True
            continue
        if package.app:
            check(package, options.id, options.project)
            package.libraries()
        print("%s: %.1f MB, %d programs, %s" % (os.path.basename(path), os.path.getsize(path) / 1e6, len(package.found),
                                                "ok" if not package.problems else "%d problems" % len(package.problems)))
        for problem in package.problems:
            print("  - " + problem)
        failed = failed or bool(package.problems)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
