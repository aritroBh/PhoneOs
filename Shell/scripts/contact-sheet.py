#!/usr/bin/env python3
"""Puts the pictures of a screen gallery run on one page (used by sim-qa.sh).

    contact-sheet.py ATTACHMENTS OUT

ATTACHMENTS is what `xcresulttool export attachments` wrote (with its manifest.json); the
gallery's files are moved out of it, so an artifact holds each picture once. In OUT it makes:

    contact-sheet.html   every screen as a row, every look (text size, bold and contrast) as a
                         column; under each picture what the checks found and what VoiceOver
                         reads, in its order. One file: the pictures are inside, scaled down.
    gallery/             the pictures in full size, under readable names; a click on a picture
                         on the page opens it when the folder lies beside the page.
    gallery-checks.txt   what the checks found, screen by screen.
    gallery-reading.txt  what VoiceOver reads, screen by screen.

Without gallery pictures it writes nothing. Names come from ScreenGallery.swift:
gallery--<screen number>.<page>--<screen>--<look>, checks--… for the findings and
reading--… for what VoiceOver reads.
"""
import base64
import html
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

# Height of a picture on the page, in pixels: text at the normal size can be read, and 250
# pictures stay under 20 MB.
THUMBNAIL_HEIGHT = 1000
LOOKS = ["normal", "largest-text", "bold-contrast"]
LOOK_TITLES = {
    "normal": "Normal",
    "largest-text": "Largest text size",
    "bold-contrast": "Bold Text, Increase Contrast",
}
# xcresulttool appends "_<number>_<UUID>.<extension>" to the name the test gave.
NAME = re.compile(r"^(gallery|checks|reading)--(\d+)\.(\d+)--(.+?)--([a-z-]+)(?:_\d+_[0-9A-Fa-f-]{36})?\.[A-Za-z]+$")


def collect(root):
    """{(screen number, page, screen): {look: {"gallery": path, "checks": path, "reading": path}}}"""
    found = {}
    with open(os.path.join(root, "manifest.json")) as f:
        manifest = json.load(f)
    for test in manifest:
        for attachment in test.get("attachments", []):
            match = NAME.match(attachment.get("suggestedHumanReadableName") or "")
            path = os.path.join(root, attachment.get("exportedFileName") or "")
            if not match or not os.path.isfile(path):
                continue
            kind, number, page, screen, look = match.groups()
            found.setdefault((int(number), int(page), screen), {}).setdefault(look, {})[kind] = path
    return found


def thumbnail(path):
    """The picture as a data URL, scaled down where macOS's sips is there to do it."""
    if shutil.which("sips"):
        with tempfile.TemporaryDirectory() as folder:
            small = os.path.join(folder, "small.jpg")
            done = subprocess.run(["sips", "-s", "format", "jpeg", "-s", "formatOptions", "70",
                                   "--resampleHeight", str(THUMBNAIL_HEIGHT), path, "--out", small],
                                  capture_output=True)
            if done.returncode == 0 and os.path.isfile(small):
                with open(small, "rb") as f:
                    return "data:image/jpeg;base64," + base64.b64encode(f.read()).decode()
    with open(path, "rb") as f:
        return "data:image/png;base64," + base64.b64encode(f.read()).decode()


def take_lines(path):
    """The lines of a text attachment, which then leaves the attachments."""
    with open(path, errors="replace") as f:
        lines = [line.strip() for line in f if line.strip()]
    os.remove(path)
    return lines


def findings(path):
    if not path:
        return ["not checked"]
    lines = take_lines(path)
    return [] if lines == ["nothing found"] else lines


def main():
    root, out = sys.argv[1], sys.argv[2]
    found = collect(root)
    if not any("gallery" in kinds for looks in found.values() for kinds in looks.values()):
        return
    folder = os.path.join(out, "gallery")
    os.makedirs(folder, exist_ok=True)
    looks = [look for look in LOOKS if any(look in row for row in found.values())]
    rows, report, readings = [], [], []
    pictures = 0
    for (number, page, screen), row in sorted(found.items()):
        title = screen if page == 1 else "%s, page %d" % (screen, page)
        cells = []
        for look in looks:
            kinds = row.get(look, {})
            if "gallery" not in kinds:
                cells.append("<td></td>")
                continue
            pictures += 1
            name = "%s.%d.%s.png" % (screen, page, look)
            picture = os.path.join(folder, name)
            shutil.move(kinds["gallery"], picture)
            lines = findings(kinds.pop("checks", None))
            report += ["%s (%s): %s" % (title, look, line) for line in lines]
            notes = "".join("<li>%s</li>" % html.escape(line) for line in lines)
            below = "<ul>%s</ul>" % notes if notes else ""
            if "reading" in kinds:
                read = take_lines(kinds.pop("reading"))
                readings += ["== %s (%s)" % (title, look)] + read + [""]
                below += "<details><summary>VoiceOver reads</summary><ol>%s</ol></details>" % (
                    "".join("<li>%s</li>" % html.escape(line) for line in read))
            cells.append('<td><a href="gallery/%s"><img loading="lazy" src="%s" alt="%s"></a>%s</td>' % (
                html.escape(name), thumbnail(picture), html.escape("%s, %s" % (title, look)), below))
        rows.append('<tr id="%s-%d"><th>%s</th>%s</tr>' % (html.escape(screen), page, html.escape(title), "".join(cells)))
    heads = "".join("<th>%s</th>" % LOOK_TITLES[look] for look in looks)
    page = """<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>Jarvis: every screen</title><style>
body { margin: 24px; background: #0e0e0f; color: #fafafa; font: 14px -apple-system, "Segoe UI", sans-serif; }
table { border-collapse: collapse; } th, td { padding: 12px; vertical-align: top; text-align: left; border-top: 1px solid #333; }
thead th { position: sticky; top: 0; background: #0e0e0f; } img { width: 300px; border: 1px solid #444; border-radius: 18px; }
ul, ol { width: 280px; margin: 8px 0 0; padding-left: 20px; font-size: 12px; overflow-wrap: anywhere; }
ul { color: #ffce2f; } summary { margin-top: 8px; color: #a6a6a6; font-size: 12px; cursor: pointer; }
</style></head><body><h1>Jarvis: every screen</h1><p>%d pictures. A picture opens in full size when the folder
<code>gallery</code> lies beside this page. Under a picture: what the checks found, and what VoiceOver reads.</p>
<table><thead><tr><th>Screen</th>%s</tr></thead><tbody>
%s
</tbody></table></body></html>
""" % (pictures, heads, "\n".join(rows))
    with open(os.path.join(out, "contact-sheet.html"), "w") as f:
        f.write(page)
    with open(os.path.join(out, "gallery-checks.txt"), "w") as f:
        f.write("\n".join(report) + ("\n" if report else "nothing found\n"))
    if readings:
        with open(os.path.join(out, "gallery-reading.txt"), "w") as f:
            f.write("\n".join(readings))
    print("contact sheet: %d pictures, %d findings" % (pictures, len(report)))


if __name__ == "__main__":
    main()
