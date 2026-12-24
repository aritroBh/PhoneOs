#!/usr/bin/env python3
"""What install-on-iphone.sh has to read on a Mac: the JSON `devicectl` writes, the teams Xcode
knows, and provisioning profiles. Everything here only reads and prints; `config` is the one
command that writes, and it writes one file.

Output is one item per line with tab-separated fields; a field with nothing in it is "-".

  iphone.py phones DEVICES_JSON            state  udid  name  iOS version  developer mode
  iphone.py processes PROCESSES_JSON       pid  executable path
  iphone.py teams                          team id  name  where it was found
  iphone.py expiry APP                     days left (one decimal)  local date and time
  iphone.py profiles APP_ID...             the profile files on this Mac made for exactly these ids
  iphone.py config FILE BUNDLE_ID TEAM     keeps the two settings in FILE (Config/Local.xcconfig)
  iphone.py setting FILE NAME              the value of NAME in FILE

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


def phones(path):
    """The iPhones in `devicectl list devices --json-output`. State: `ready` (paired and within
    reach), `unpaired` (within reach, this Mac is not trusted yet), `away` (known, not connected)."""
    with open(path, encoding="utf-8") as f:
        devices = section(json.load(f), "result").get("devices")
    for device in devices if isinstance(devices, list) else []:
        hardware, props = section(device, "hardwareProperties"), section(device, "deviceProperties")
        link = section(device, "connectionProperties")
        if hardware.get("platform") != "iOS" or hardware.get("deviceType") != "iPhone" or not hardware.get("udid"):
            continue
        if hardware.get("reality", "physical") != "physical":
            continue
        if link.get("tunnelState") == "unavailable":
            state = "away"
        elif link.get("pairingState", "paired") != "paired":
            state = "unpaired"
        else:
            state = "ready"
        line(state, hardware["udid"], props.get("name") or hardware.get("marketingName"),
             props.get("osVersionNumber"), props.get("developerModeStatus"))


def processes(path):
    with open(path, encoding="utf-8") as f:
        found = section(json.load(f), "result").get("runningProcesses")
    for process in found if isinstance(found, list) else []:
        if isinstance(process, dict) and process.get("processIdentifier") and process.get("executable"):
            line(process["processIdentifier"], process["executable"])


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


def main(arguments):
    commands = {"phones": (phones, 1), "processes": (processes, 1), "teams": (teams, 0), "expiry": (expiry, 1),
                "config": (config, 3), "setting": (setting, 2)}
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
