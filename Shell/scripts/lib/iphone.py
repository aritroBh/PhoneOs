#!/usr/bin/env python3
"""What install-on-iphone.sh has to read on a Mac: the JSON `devicectl` writes, the teams Xcode
knows, and provisioning profiles. Everything here only reads and prints, except `config`,
`without` and `rename`, which write the one file they name.

Output is one item per line with tab-separated fields; a field with nothing in it is "-".

  iphone.py phones DEVICES_JSON            state  udid  name  iOS version  developer mode  link
  iphone.py processes PROCESSES_JSON       pid  executable path
  iphone.py layout JSON                    the fields in a file of `devicectl`, without what they hold
  iphone.py teams                          team id  name  where it was found
  iphone.py expiry APP                     days left (one decimal)  local date and time
  iphone.py profiles APP_ID...             the profile files on this Mac made for exactly these ids
  iphone.py config FILE BUNDLE_ID TEAM     keeps the two settings in FILE (Config/Local.xcconfig)
  iphone.py setting FILE NAME              the value of NAME in FILE
  iphone.py without PLIST KEY NEW_FILE     writes PLIST to NEW_FILE, without KEY
  iphone.py rename INFO_PLIST BUNDLE_ID    puts another bundle id into INFO_PLIST
  iphone.py clean                          copies its input, without names and control characters

Written for the Python that comes with the Xcode command line tools (3.9).
"""
import datetime
import json
import os
import plistlib
import re
import subprocess
import sys

TEAM = re.compile(r"[A-Z0-9]{10}\Z")


def field(value):
    """One field of a line: no tabs, line ends or other control characters inside."""
    text = "".join(c if c.isprintable() else " " for c in str(value if value is not None else "")).strip()
    return text or "-"


def line(*fields):
    print("\t".join(field(f) for f in fields))


def section(value, key):
    part = value.get(key) if isinstance(value, dict) else None
    return part if isinstance(part, dict) else {}


# Xcode 27 writes these values twice: in the three old sections, which Apple's release notes say
# will go, and below `properties`. Four of the new places are known (another project compared both on
# Xcode 27.2 and 27.3); any other value is looked for by the name it had.
NEW_PLACES = {"udid": ("hardware", "udid"), "deviceType": ("hardware", "productFamily"), "reality": ("hardware", "fidelity"),
              "tunnelState": ("connection", "state")}


def known(device, old_section, name):
    """What the Mac says about a device under this name, in the old section or the new one."""
    if name in section(device, old_section):
        return section(device, old_section)[name]
    properties = section(device, "properties")
    if name in NEW_PLACES:
        part, new_name = NEW_PLACES[name]
        return section(properties, part).get(new_name)
    places = [properties]
    for place in places:
        if name in place:
            return place[name]
        places += [p for p in place.values() if isinstance(p, dict)]
    return None


def phones(path):
    """The iPhones in `devicectl list devices --json-output`. State: `ready` (paired and within
    reach), `unpaired` (within reach, this Mac is not trusted yet), `away` (known, not connected).
    Link: `wifi` for one that is only on the same network, `cable` for every other."""
    with open(path, encoding="utf-8") as f:
        devices = section(json.load(f), "result").get("devices")
    for device in devices if isinstance(devices, list) else []:
        udid = known(device, "hardwareProperties", "udid")
        if known(device, "hardwareProperties", "platform") not in ("iOS", None) or known(device, "hardwareProperties", "deviceType") != "iPhone" or not udid:
            continue
        # Xcode 27.2 was seen to leave this out for a real iPhone.
        if known(device, "hardwareProperties", "reality") not in ("physical", None):
            continue
        if known(device, "connectionProperties", "tunnelState") == "unavailable":
            state = "away"
        elif known(device, "connectionProperties", "pairingState") not in ("paired", None):
            state = "unpaired"
        else:
            state = "ready"
        line(state, udid, known(device, "deviceProperties", "name") or known(device, "hardwareProperties", "marketingName"),
             known(device, "deviceProperties", "osVersionNumber"), known(device, "deviceProperties", "developerModeStatus"),
             "wifi" if known(device, "connectionProperties", "transportType") == "localNetwork" else "cable")


def processes(path):
    with open(path, encoding="utf-8") as f:
        found = section(json.load(f), "result").get("runningProcesses")
    for process in found if isinstance(found, list) else []:
        if isinstance(process, dict) and process.get("processIdentifier") and process.get("executable"):
            line(process["processIdentifier"], process["executable"])


# Fields that hold one of a few words, or a version: their values say nothing about whose iPhone
# it is. Everything else (names, serial numbers, addresses) stays out of `layout`.
PLAIN = ("platform", "deviceType", "productFamily", "productType", "reality", "fidelity", "pairingState", "tunnelState", "state",
         "transportType", "developerModeStatus", "bootState", "osVersionNumber", "jsonVersion", "outcome")


def layout(path):
    """Which fields Xcode writes on this Mac. It replaces some of them (Xcode 27: `properties` for
    the three `...Properties`), and this shows by which."""
    fields = {}

    def visit(value, place):
        if isinstance(value, dict):
            for key, part in value.items():
                visit(part, place + "." + key if place else key)
        elif isinstance(value, list):
            for part in value:
                visit(part, place + "[]")
        else:
            seen = fields.setdefault(place, set())
            if place.rsplit(".", 1)[-1] in PLAIN:
                seen.add(str(value))

    with open(path, encoding="utf-8") as f:
        visit(json.load(f), "")
    for place in sorted(fields):
        line(place, ", ".join(sorted(fields[place])) or None)


def output(*command):
    """What `command` prints, or nothing when it fails or is not there."""
    try:
        done = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=30, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return b""
    return done.stdout if done.returncode == 0 else b""


def profile(path):
    """The property list inside a provisioning profile (a signed message around plain XML)."""
    try:
        with open(path, "rb") as f:
            data = f.read()
        start, end = data.index(b"<?xml"), data.rindex(b"</plist>") + len(b"</plist>")
        found = plistlib.loads(data[start:end])
    except (OSError, ValueError, plistlib.InvalidFileException):
        return {}
    return found if isinstance(found, dict) else {}


def profile_files():
    # Xcode 16 moved them; older ones stay in the old folder.
    for folder in ("~/Library/Developer/Xcode/UserData/Provisioning Profiles", "~/Library/MobileDevice/Provisioning Profiles"):
        folder = os.path.expanduser(folder)
        names = sorted(os.listdir(folder)) if os.path.isdir(folder) else []
        for name in names:
            if name.endswith(".mobileprovision"):
                yield os.path.join(folder, name)


def teams():
    """Three places, because no single one always knows: Xcode's own account list (reported to be
    empty with Xcode 27), the profiles Xcode made, and the signing certificates."""
    found = {}

    def add(team, name, where):
        if isinstance(team, str) and TEAM.match(team):
            found.setdefault(team, (name, where))

    try:
        settings = plistlib.loads(output("defaults", "export", "com.apple.dt.Xcode", "-") or b"")
    except (ValueError, plistlib.InvalidFileException):
        settings = {}
    for key in ("IDEProvisioningTeams", "IDEProvisioningTeamByIdentifier"):
        for listed in section(settings, key).values():
            for team in listed if isinstance(listed, list) else [listed]:
                if isinstance(team, dict):
                    add(team.get("teamID"), team.get("teamName"), "Xcode's accounts")
    for path in profile_files():
        info = profile(path)
        for team in info.get("TeamIdentifier") or []:
            add(team, info.get("TeamName"), "a provisioning profile")
    pem = output("security", "find-certificate", "-a", "-c", "Apple Development", "-p").decode("ascii", "replace")
    for certificate in re.findall(r"-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----", pem, re.S):
        try:
            subject = subprocess.run(["openssl", "x509", "-noout", "-subject"], input=certificate.encode(), stdout=subprocess.PIPE,
                                     stderr=subprocess.DEVNULL, timeout=30, check=False).stdout.decode("utf-8", "replace")
        except (OSError, subprocess.TimeoutExpired):
            continue
        unit = re.search(r"OU ?= ?([A-Z0-9]{10})\b", subject)
        owner = re.search(r"(?:^|[/,]) ?O ?= ?([^/,\n]+)", subject)
        if unit:
            add(unit.group(1), owner.group(1) if owner else None, "a signing certificate")
    for team, (name, where) in sorted(found.items()):
        line(team, name, where)


def expiry(app):
    ends = profile(os.path.join(app, "embedded.mobileprovision")).get("ExpirationDate")
    if not isinstance(ends, datetime.datetime):
        sys.exit("no provisioning profile with an end date in " + app)
    ends = ends.replace(tzinfo=datetime.timezone.utc)
    left = (ends - datetime.datetime.now(datetime.timezone.utc)).total_seconds() / 86400
    line("%.1f" % left, ends.astimezone().strftime("%A, %d %B %Y, %H:%M"))


def profiles(ids):
    for path in profile_files():
        info = profile(path)
        prefixes = info.get("ApplicationIdentifierPrefix") or []
        app_id = section(info, "Entitlements").get("application-identifier")
        if any(app_id == "%s.%s" % (prefix, i) for prefix in prefixes for i in ids):
            print(path)


def config(path, bundle_id, team):
    """Replaces the two settings and leaves every other line of the owner's file as it is."""
    kept = []
    if os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            kept = [l.rstrip("\n") for l in f if not re.match(r"\s*(JARVIS_BUNDLE_ID|DEVELOPMENT_TEAM)\s*=", l)]
    else:
        kept = ["// Your own installation of Jarvis (Jarvis.xcconfig explains the two settings). Git ignores this file."]
    kept += ["JARVIS_BUNDLE_ID = " + bundle_id, "DEVELOPMENT_TEAM = " + team]
    with open(path + ".new", "w", encoding="utf-8") as f:
        f.write("\n".join(kept) + "\n")
    os.replace(path + ".new", path)


def setting(path, name):
    if not os.path.exists(path):
        return
    with open(path, encoding="utf-8") as f:
        values = [m.group(1) for m in (re.match(r"\s*%s\s*=\s*([^\s/;]*)" % re.escape(name), l) for l in f) if m]
    if values and values[-1]:
        print(values[-1])


def without(path, key, new_file):
    with open(path, "rb") as f:
        content = plistlib.load(f)
    content.pop(key, None)
    with open(new_file, "wb") as f:
        plistlib.dump(content, f)


def rename(path, bundle_id):
    with open(path, "rb") as f:
        data = f.read()
    info = plistlib.loads(data)
    info["CFBundleIdentifier"] = bundle_id
    with open(path, "wb") as f:
        plistlib.dump(info, f, fmt=plistlib.FMT_BINARY if data.startswith(b"bplist") else plistlib.FMT_XML)


# What a terminal acts on instead of showing it, and what turns text around.
CONTROL = re.compile("[\x00-\x08\x0b-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]")
# An e-mail address, but not a picture's name (`x@2x.png`).
MAIL = re.compile(r"[\w.%+-]+@(?!\dx\.)[\w-]+(?:\.[\w-]+)+")
SIGNER = re.compile(r"\b(Apple Development|Apple Distribution|iPhone Developer|iPhone Distribution): [^(\n]*\(")


def clean():
    """For a log that the owner may be asked to send, and that is shown in a terminal: Xcode names
    the Apple ID with every signature it makes, and the Mac's user in every path."""
    home = os.path.expanduser("~").rstrip("/")
    for raw in sys.stdin.buffer:
        text = CONTROL.sub("", raw.decode("utf-8", "replace"))
        text = MAIL.sub("(e-mail address)", SIGNER.sub(r"\1: (name) (", text))
        if len(home) > 1:
            text = text.replace(home + "/", "~/")
        sys.stdout.buffer.write(text.encode("utf-8"))
        sys.stdout.buffer.flush()


def main(arguments):
    commands = {"clean": (clean, 0), "phones": (phones, 1), "processes": (processes, 1), "layout": (layout, 1), "teams": (teams, 0), "expiry": (expiry, 1),
                "config": (config, 3), "setting": (setting, 2), "without": (without, 3), "rename": (rename, 2)}
    if arguments and arguments[0] == "profiles" and len(arguments) > 1:
        return profiles(arguments[1:])
    if not arguments or arguments[0] not in commands or len(arguments) - 1 != commands[arguments[0]][1]:
        sys.exit(__doc__)
    try:
        commands[arguments[0]][0](*arguments[1:])
    except (OSError, ValueError) as error:
        sys.exit("iphone.py %s: %s" % (arguments[0], error))


if __name__ == "__main__":
    main(sys.argv[1:])
