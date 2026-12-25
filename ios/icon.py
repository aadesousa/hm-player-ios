#!/usr/bin/env python3
"""Draws the app icon (own drawing, no game art) into this folder's icons/. Needs Pillow; run only to change the icon."""
from math import cos, pi, sin
from pathlib import Path

from PIL import Image, ImageDraw

N = 1024
SIZES = {"AppIcon60x60@2x.png": 120, "AppIcon60x60@3x.png": 180,
         "AppIcon76x76@2x~ipad.png": 152, "AppIcon83.5x83.5@2x~ipad.png": 167}


def mix(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


image = Image.new("RGB", (N, N))
draw = ImageDraw.Draw(image)
for y in range(N):  # evening sky
    draw.line([(0, y), (N, y)], fill=mix((38, 8, 82), (255, 45, 140), y / N))
sun = Image.new("L", (N, N))
sun_draw = ImageDraw.Draw(sun)
sun_draw.ellipse([212, 190, 812, 790], fill=255)
for i in range(6):  # stripes, wider towards the horizon
    y = 500 + i * 52
    sun_draw.rectangle([0, y, N, y + 8 + i * 5], fill=0)
glow = Image.new("RGB", (N, N))
glow_draw = ImageDraw.Draw(glow)
for y in range(N):
    glow_draw.line([(0, y), (N, y)], fill=mix((255, 235, 90), (255, 90, 90), min(1, max(0, (y - 190) / 600))))
image.paste(glow, mask=sun)
dark = (22, 4, 48)
draw.rectangle([0, 800, N, N], fill=dark)
trunk = [(690 - 60 * sin(t / 20 * pi / 2), 830 - 480 * t / 20) for t in range(21)]
for i, (x, y) in enumerate(trunk):
    w = 26 - i * 0.6
    draw.ellipse([x - w, y - 16, x + w, y + 16], fill=dark)
top = trunk[-1]
for angle in (-200, -168, -135, -90, -45, -12, 20):  # palm leaves
    a = angle * pi / 180
    upper, lower = [], []
    for k in range(21):
        t = k / 20
        x = top[0] + 270 * t * cos(a)
        y = top[1] + 200 * t * sin(a) + 190 * t * t
        w = 34 * sin(pi * min(1, t * 1.02)) + 2
        upper.append((x, y - w))
        lower.append((x, y + w * 0.4))
    draw.polygon(upper + lower[::-1], fill=dark)
out = Path(__file__).parent / "icons"
out.mkdir(exist_ok=True)
for name, size in SIZES.items():
    image.resize((size, size), Image.LANCZOS).save(out / name, optimize=True)
