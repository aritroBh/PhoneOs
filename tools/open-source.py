#!/usr/bin/env python3
"""The open-source parts inside the app, with the licences their authors ask to be passed on.

    python3 tools/open-source.py           writes Shell/App/Jarvis/Resources/open-source.json
    python3 tools/open-source.py --check   says what is out of date and exits with 1

The app shows the list under Control > About. The Rust packages come from `cargo tree` for the
iPhone build. Anything else that is built into the app or shipped with it (a C library, a model
file, a font) goes into PARTS below: a licence text it needs is a file of this repository.
"""
import json
import os
import re
import subprocess
import sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CORE = os.path.join(REPO, "core")
OUT = os.path.join(REPO, "Shell/App/Jarvis/Resources/open-source.json")

# What identifies the text of a licence. In the order of choice where an author offers several.
LICENCES = [
    ("MIT", "Permission is hereby granted, free of charge"),
    ("BSD-3-Clause", "Redistribution and use in source and binary forms"),
    ("BSD-2-Clause", "Redistribution and use in source and binary forms"),
    ("ISC", "Permission to use, copy, modify, and"),
    ("Zlib", "This software is provided 'as-is'"),
    ("MPL-2.0", None),
    ("Apache-2.0", "Apache License"),
]
MPL = """This part is available under the Mozilla Public License, version 2.0.

The licence: https://mozilla.org/MPL/2.0/
The source of this part, unchanged: {source}
"""


def text(*parts):
    with open(os.path.join(REPO, *parts), encoding="utf-8") as f:
        return f.read()


def rust_version():
    return re.search(r'channel *= *"([^"]+)"', text("core/rust-toolchain.toml")).group(1)


def cargo(*args):
    done = subprocess.run(["cargo", *args], cwd=CORE, capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"open-source: cargo {args[0]} failed\n{done.stderr}")
    return done.stdout


def packages():
    """The packages cargo knows for the iPhone build, by name and version ("v1.2.3")."""
    metadata = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", "aarch64-apple-ios",
                                "--features", FEATURES))
    return {(p["name"], "v" + p["version"]): p for p in metadata["packages"]}


# What scripts/build-xcframework.sh builds the iPhone's library with.
FEATURES = "jarvis-llm/llama"
UNICODE = "\nIt contains data of the Unicode Character Database:\n\n"


def rust_library(_):
    return ("Rust standard library", rust_version(), "MIT", "https://github.com/rust-lang/rust",
            "Copyright (c) The Rust Project Developers (see https://thanks.rust-lang.org)\n\n"
            + text("tools/licences/MIT.txt") + UNICODE + text("tools/licences/Unicode-3.0.txt"))


def llama_cpp(known):
    """The C++ sources inside the package llama-cpp-sys-2."""
    package = next(p for (name, _), p in known.items() if name == "llama-cpp-sys-2")
    with open(os.path.join(os.path.dirname(package["manifest_path"]), "llama.cpp/LICENSE"), encoding="utf-8") as f:
        licence = f.read()
    return ("llama.cpp", "in llama-cpp-sys-2 " + package["version"], "MIT", "https://github.com/ggml-org/llama.cpp",
            licence + "\nParts of it, under the same licence: Copyright 2024 Mozilla Foundation (sgemm); "
            "Copyright (c) 2023 Jeffrey Quesnelle and Bowen Peng (YaRN).\n"
            + UNICODE + text("tools/licences/Unicode-3.0.txt"))


def wake_word(_):
    """The network that hears "Hey Jarvis": its notice names what it was made from."""
    return ("LiveKit WakeWord", "2 (changed)", "Apache-2.0", "https://github.com/livekit/livekit-wakeword",
            text("core/jarvis-wake/model/NOTICE") + "\n" + text("core/jarvis-wake/model/LICENSE"))


# Parts that are no Rust package of the core: name, version, licence, source, text.
PARTS = [rust_library, llama_cpp, wake_word]
# Packages that name their licence and come without its text.
WITHOUT_TEXT = {
    "llama-cpp-sys-2": ("MIT", "Copyright (c) the authors of llama-cpp-rs\n\n" + text("tools/licences/MIT.txt")),
}


def licence_text(package, licence, mark):
    if licence == "MPL-2.0":
        return MPL.format(source=package["repository"])
    folder = os.path.dirname(package["manifest_path"])
    names = [n for n in sorted(os.listdir(folder)) if re.match(r"(?i)(un)?licen[cs]e|copying", n)]
    # The file named after the licence first: LICENSE-MIT before LICENSE.
    names.sort(key=lambda n: licence.split("-")[0].lower() not in n.lower())
    for name in names:
        with open(os.path.join(folder, name), encoding="utf-8") as f:
            found = f.read()
        if mark in " ".join(found.split()):
            return found
    return None


def rust_packages(known):
    tree = cargo("tree", "-p", "jarvis-ffi", "--no-default-features", "--features", FEATURES,
                 "--target", "aarch64-apple-ios", "-e", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}")
    # "name v1.2.3", and for our own crates and repeated ones something behind it.
    linked = {tuple(line.split()[:2]) for line in tree.splitlines() if line and "(/" not in line}
    problems = []
    for key in sorted(linked):
        package = known[key]
        if key[0] in WITHOUT_TEXT:
            licence, words = WITHOUT_TEXT[key[0]]
            yield (package["name"], package["version"], licence, package["repository"], words)
            continue
        offered = re.split(r"\s+OR\s+|/", (package["license"] or "").strip("()"))
        for licence, mark in LICENCES:
            if licence in offered:
                words = licence_text(package, licence, mark)
                if words:
                    source = package["repository"] or "https://crates.io/crates/" + package["name"]
                    yield (package["name"], package["version"], licence, source, words)
                    break
        else:
            problems.append(f"{package['name']} {package['version']} ({package['license']})")
    if problems:
        sys.exit("open-source: no licence text found for: " + ", ".join(problems)
                 + ". Add it to PARTS or teach LICENCES about it.")


def wanted():
    known = packages()
    parts = [part(known) for part in PARTS] + list(rust_packages(known))
    parts.sort(key=lambda p: (p[0].lower(), p[1]))
    rows = [dict(name=n, version=v, licence=l, source=s, text="\n".join(x.rstrip() for x in t.strip().splitlines()) + "\n")
            for n, v, l, s, t in parts]
    return json.dumps(rows, ensure_ascii=False, indent=1) + "\n"


def main():
    new = wanted()
    old = ""
    if os.path.exists(OUT):
        with open(OUT, encoding="utf-8") as f:
            old = f.read()
    if sys.argv[1:] == ["--check"]:
        if new != old:
            names = [{(r["name"], r["version"]) for r in json.loads(x or "[]")} for x in (old, new)]
            sys.exit("open-source: the licence list of the app is out of date. Run: python3 tools/open-source.py\n"
                     f"  no longer in the app: {sorted(names[0] - names[1])}\n  new in the app: {sorted(names[1] - names[0])}")
        print(f"open-source: {len(json.loads(new))} parts, up to date")
        return
    if sys.argv[1:]:
        sys.exit(__doc__)
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w", encoding="utf-8") as f:
        f.write(new)
    print(f"open-source: {len(json.loads(new))} parts written to {os.path.relpath(OUT, REPO)}")


if __name__ == "__main__":
    main()
