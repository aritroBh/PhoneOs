#!/usr/bin/env python3
"""Draws the app icon in the app's own shapes and colours.

    python3 icon.py                    the chosen icon into the app's asset catalog (light, dark
                                       and tinted, 1024 px each)
    python3 icon.py --candidates DIR   every candidate, in full size and in the sizes a phone
                                       shows, for comparison

Needs Pillow. Drawn four times larger and scaled down, so edges are smooth and the result is
the same on every machine.

The language is the app's (App/Jarvis/Design/Theme.swift): flat graphite surfaces, a thin light
edge, white for what matters, and one colour, the "tally" orange, which only ever means that
Jarvis is acting. No shadows, no gradients. iOS cuts the corners, so nothing is drawn along
the icon's edge.
"""
import argparse
import math
import os

from PIL import Image, ImageDraw

SIZE = 1024
SCALE = 4
HERE = os.path.dirname(os.path.abspath(__file__))
ICON_SET = os.path.join(HERE, "..", "App", "Jarvis", "Assets.xcassets", "AppIcon.appiconset")

# Theme.swift
GROUND = (0x0E, 0x0E, 0x0F, 255)
SURFACE = (0x18, 0x18, 0x1A, 255)
RAISED = (0x24, 0x24, 0x27, 255)
WHITE = (0xFA, 0xFA, 0xFA, 255)
TALLY = (0xFF, 0x7A, 0x1A, 255)
EDGE = (0x6E, 0x6E, 0x73, 255)      # the bezel, lighter than on a screen: it must hold at 29 pt

CLEAR = (0, 0, 0, 0)
# The live view's pointer (LiveScreenView.swift, PointerArrow), on its 12.6 x 19.6 grid.
POINTER = [(0, 0), (0, 16.5), (4.2, 12.6), (7.0, 19.6), (9.8, 18.4), (7.1, 11.6), (12.6, 11.6)]


class Palette:
    """The colours of one appearance."""

    def __init__(self, ground, panel, edge, ink, accent, accent_edge):
        self.ground, self.panel, self.edge = ground, panel, edge
        self.ink, self.accent, self.accent_edge = ink, accent, accent_edge


# Dark: iOS puts its own dark ground behind a transparent one. Tinted: iOS colours the grey
# values, so the accent is the lightest part.
LIGHT = Palette(SURFACE, RAISED, EDGE, WHITE, TALLY, WHITE)
DARK = Palette(CLEAR, RAISED, EDGE, WHITE, TALLY, WHITE)
TINTED = Palette(CLEAR, (0x20, 0x20, 0x20, 255), (0x78, 0x78, 0x78, 255), (0xA8, 0xA8, 0xA8, 255), WHITE, (0x20, 0x20, 0x20, 255))


def px(value):
    return int(round(value * SCALE))


def rounded(draw, box, radius, fill=None, outline=None, width=0):
    draw.rounded_rectangle([px(v) for v in box], px(radius), fill=fill, outline=outline, width=px(width))


def dot(draw, x, y, radius, fill):
    draw.ellipse([px(x - radius), px(y - radius), px(x + radius), px(y + radius)], fill=fill)


def line(draw, points, width, fill):
    """A line with round ends and joins."""
    draw.line([(px(x), px(y)) for x, y in points], fill=fill, width=px(width), joint="curve")
    for x, y in points:
        dot(draw, x, y, width / 2, fill)


def pointer(draw, x, y, height, fill, edge, edge_width):
    """The live view's pointer with its tip at (x, y) and a rounded edge around it."""
    unit = height / 19.6
    corners = [(x + a * unit, y + b * unit) for a, b in POINTER]
    line(draw, corners + corners[:1], edge_width * 2, edge)
    draw.polygon([(px(a), px(b)) for a, b in corners], fill=fill)
    line(draw, corners + corners[:1], unit * 0.7, fill)


def candidate_pointer(draw, p):
    """The phone and the live view's pointer: what the owner sees when Jarvis works."""
    rounded(draw, (272, 112, 752, 912), 116, fill=p.panel, outline=p.edge, width=20)
    rounded(draw, (442, 172, 582, 202), 15, fill=p.edge)
    pointer(draw, 384, 336, 420, p.accent, p.accent_edge, 30)


def candidate_letter(draw, p):
    """A small j: a white stroke, and the status dot over it in the colour of acting."""
    # The hook is part of a circle around (cx, cy).
    cx, cy, r = 424, 664, 158
    arc = [(cx + r * math.cos(math.radians(a)), cy + r * math.sin(math.radians(a))) for a in range(0, 124, 2)]
    line(draw, [(cx + r, 424)] + arc, 124, p.ink)
    dot(draw, cx + r, 240, 84, p.accent)


def candidate_target(draw, p):
    """The outline Jarvis draws around the control it asks about, and the touch in it."""
    rounded(draw, (212, 332, 812, 692), 120, fill=p.panel, outline=p.accent, width=44)
    dot(draw, 512, 512, 74, p.ink)


CANDIDATES = {"pointer": candidate_pointer, "letter": candidate_letter, "target": candidate_target}
CHOSEN = "pointer"


def render(name, palette):
    image = Image.new("RGBA", (SIZE * SCALE, SIZE * SCALE), palette.ground)
    CANDIDATES[name](ImageDraw.Draw(image), palette)
    image = image.resize((SIZE, SIZE), Image.LANCZOS)
    # The App Store refuses a light icon with an alpha channel.
    return image if palette.ground == CLEAR else image.convert("RGB")


def masked(image, size, ground=(0x5A, 0x64, 0x70)):
    """The icon as a Home Screen shows it: small, corners cut, on a wallpaper."""
    corners = Image.new("L", (size * SCALE, size * SCALE), 0)
    # iOS rounds an icon's corners at about 22.4 % of its side.
    ImageDraw.Draw(corners).rounded_rectangle((0, 0, size * SCALE - 1, size * SCALE - 1), int(size * SCALE * 0.224), fill=255)
    canvas = Image.new("RGB", (size, size), ground)
    backed = Image.new("RGB", image.size, (0x12, 0x12, 0x13))
    backed.paste(image, mask=image.getchannel("A") if image.mode == "RGBA" else None)
    canvas.paste(backed.resize((size, size), Image.LANCZOS), mask=corners.resize((size, size), Image.LANCZOS))
    return canvas


def write_candidates(folder):
    os.makedirs(folder, exist_ok=True)
    # 180, 120, 87 and 58 px: Home Screen, Spotlight, Settings, notifications.
    sizes = [360, 180, 120, 87, 58]
    sheet = Image.new("RGB", (40 + sum(s + 40 for s in sizes) + 2 * 400, len(CANDIDATES) * 400 + 40), (0x5A, 0x64, 0x70))
    for row, name in enumerate(CANDIDATES):
        looks = [render(name, p) for p in (LIGHT, DARK, TINTED)]
        looks[0].save(os.path.join(folder, name + ".png"))
        x, y = 40, 40 + row * 400
        for size in sizes:
            sheet.paste(masked(looks[0], size), (x, y))
            x += size + 40
        for look in looks[1:]:
            sheet.paste(masked(look, 360), (x, y))
            x += 400
    sheet.save(os.path.join(folder, "candidates.png"))


def write_icon():
    os.makedirs(ICON_SET, exist_ok=True)
    for suffix, palette in (("", LIGHT), ("-Dark", DARK), ("-Tinted", TINTED)):
        render(CHOSEN, palette).save(os.path.join(ICON_SET, "AppIcon%s.png" % suffix), optimize=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--candidates", metavar="DIR")
    arguments = parser.parse_args()
    write_candidates(arguments.candidates) if arguments.candidates else write_icon()
