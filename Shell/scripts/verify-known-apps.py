#!/usr/bin/env python3
"""Checks the bundle ids of the app catalog against the App Store.

Reads Sources/JarvisKit/App/KnownAppData.swift and asks itunes.apple.com/lookup for every id,
many at a time, one storefront after another until each is found. Apple's own apps are
listed when the App Store does not carry them (most are part of iOS), and do not fail the
run. Standard library only.

    python3 Shell/scripts/verify-known-apps.py          # exit 1: an id was not found
    python3 Shell/scripts/verify-known-apps.py --names  # also print the App Store names
"""

import json
import pathlib
import sys
import time
import urllib.parse
import urllib.request

TABLE = pathlib.Path(__file__).resolve().parent.parent / "Sources/JarvisKit/App/KnownAppData.swift"
# The storefronts of the countries the catalog was made for.
COUNTRIES = ["us", "de", "gb", "fr", "es", "it", "in", "br"]
# Ids in one request; longer addresses start to be refused.
BATCH = 50
# The API is documented at about 20 requests a minute.
PAUSE_SECONDS = 3.0
# A refused request is tried again after this long, so many times.
RETRY_SECONDS = 60
TRIES = 10


def entries():
    """(category, bundle id, name) for every line of the table."""
    inside = False
    for line in TABLE.read_text(encoding="utf-8").splitlines():
        if line.strip() == '"""':
            inside = False
        elif line.endswith('"""'):
            inside = True
        elif inside:
            category, bundle_id, name, _ = line.strip().split("|")
            yield category, bundle_id, name


def lookup(ids, country):
    query = urllib.parse.urlencode({"bundleId": ",".join(ids), "country": country}, safe=",")
    request = urllib.request.Request(
        "https://itunes.apple.com/lookup?" + query, headers={"User-Agent": "known-apps-check"}
    )
    for _ in range(TRIES):
        try:
            with urllib.request.urlopen(request, timeout=30) as reply:
                return json.load(reply)["results"]
        except (OSError, ValueError) as error:
            print(f"retrying after {error}", file=sys.stderr)
            time.sleep(RETRY_SECONDS)
    sys.exit("the App Store did not answer; nothing was verified")


def main():
    apps = list(entries())
    found = {}
    for country in COUNTRIES:
        left = [bundle_id for _, bundle_id, _ in apps if bundle_id not in found]
        for start in range(0, len(left), BATCH):
            for result in lookup(left[start : start + BATCH], country):
                found[result["bundleId"]] = result["trackName"]
            time.sleep(PAUSE_SECONDS)
    missing = [(i, n) for _, i, n in apps if i not in found]
    apple = [m for m in missing if m[0].startswith("com.apple.")]
    third = [m for m in missing if m not in apple]
    if "--names" in sys.argv:
        for _, bundle_id, name in apps:
            if bundle_id in found:
                print(f"{bundle_id}\t{name}\t{found[bundle_id]}")
    print(f"{len(apps)} apps, {len(found)} found in the App Store")
    print(f"{len(apple)} Apple apps not in the App Store: {', '.join(n for _, n in apple)}")
    print(f"{len(third)} third-party ids not found")
    for bundle_id, name in third:
        print(f"  {name}: {bundle_id}")
    return 1 if third else 0


if __name__ == "__main__":
    sys.exit(main())
