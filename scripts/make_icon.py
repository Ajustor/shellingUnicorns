# Usage: python scripts/make_icon.py ../browsingUnicorns/assets/icon.png assets/icon.png assets/icon.ico preview.png assets/icon-64.rgba
# Needs Pillow. Redraws browsingUnicorns' globe as a terminal window.
"""shellingUnicorns' icon: the suite's unicorn (browsingUnicorns' icon),
the globe replaced by a terminal window with the `>_` prompt, in the same
neon style as dictatingUnicorns' microphone. Steps 1, 2 and 4 are
dictatingUnicorns' own, tuned on browsingUnicorns' icon.

The last argument gets the icon at 64 x 64 as raw RGBA bytes (16 384
bytes): the window icon, without a PNG decoder in `presentation`."""
import sys
from PIL import Image, ImageDraw, ImageFilter

src, out_png, out_ico, preview, out_rgba = sys.argv[1:6]
im = Image.open(src).convert("RGBA")
W, H = im.size
px = im.load()
orig = im.copy()
opx = orig.load()

# 1. Background model by row, sampled right of the globe, extrapolated below.
rows = {}
for y in range(90, 215):
    rows[y] = opx[247, y][:3]
(y0, c0), (y1, c1) = (150, rows[150]), (214, rows[214])
def bg(y):
    if y in rows:
        return rows[y]
    t = (y - y0) / (y1 - y0)
    return tuple(max(0, round(a + (b - a) * t)) for a, b in zip(c0, c1))

# 2. Erase the globe and its glow (bluish/greenish pixels), not the hoof
#    (purple: g < r) nor the leg (light lavender).
cx, cy, R = 204, 206, 60
for y in range(161, H):
    for x in range(150, W):
        if (x - cx) ** 2 + (y - cy) ** 2 > R * R:
            continue
        r, g, b, a = opx[x, y]
        if a == 0:
            continue
        if 164 <= x <= 178 and 180 <= y <= 196 and b - r > 12 and r < 225 and not (g < r - 5):
            px[x, y] = (*bg(y), a)
            continue
        light = r > 170 and abs(g - r) < 18 and b - r < 45
        hoof = g < r - 5 and r > 70
        bb = bg(y)[2]
        if not light and not hoof and (g > r + 4 or b > bb + 8):
            px[x, y] = (*bg(y), a)

# 3. A terminal window with the `>_` prompt, drawn 4x then reduced for
#    smooth edges, in the same neon style and place as dictatingUnicorns'
#    microphone.
S = 4
layer = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
d = ImageDraw.Draw(layer)
def s(*v):
    return [round(c * S) for c in v]
CYAN = (90, 225, 245, 255)
BODY = (38, 92, 170, 255)
BODY_HI = (74, 140, 215, 255)
DARK = (22, 40, 88, 255)
cx, cy = 195, 205            # centre of the window
half_w, half_h = 32, 25      # about 64 x 50 px
left, right = cx - half_w, cx + half_w
top, bottom = cy - half_h, cy + half_h
bar = top + 11               # bottom of the title band
# glow
glow = Image.new("RGBA", layer.size, (0, 0, 0, 0))
gd = ImageDraw.Draw(glow)
gd.rounded_rectangle(s(left - 4, top - 4, right + 4, bottom + 4), radius=12 * S, fill=(60, 200, 240, 110))
glow = glow.filter(ImageFilter.GaussianBlur(6 * S))
layer.alpha_composite(glow)
# body and outline
d.rounded_rectangle(s(left, top, right, bottom), radius=8 * S, fill=BODY, outline=CYAN, width=3 * S)
# title band, inside the outline, with three dots
d.rounded_rectangle(s(left + 3, top + 3, right - 3, bar), radius=5 * S, fill=DARK)
d.rectangle(s(left + 3, bar - 4, right - 3, bar), fill=DARK)
d.line(s(left + 3, bar, right - 3, bar), fill=CYAN, width=2 * S)
for i in range(3):
    dx = left + 10 + i * 7
    d.ellipse(s(dx - 2, top + 5, dx + 2, top + 9), fill=CYAN)
# highlight on the left of the body
d.rounded_rectangle(s(left + 5, bar + 5, left + 8, bottom - 6), radius=1.5 * S, fill=BODY_HI)
# the prompt: chevron `>` then underscore `_`
px0, py0 = left + 18, bar + 8
mid = (bar + bottom) / 2 + 1
d.line(s(px0, py0, px0 + 11, mid), fill=CYAN, width=4 * S)
d.line(s(px0 + 11, mid, px0, 2 * mid - py0), fill=CYAN, width=4 * S)
for x, y in ((px0, py0), (px0 + 11, mid), (px0, 2 * mid - py0)):
    d.ellipse(s(x - 2, y - 2, x + 2, y + 2), fill=CYAN)
uy = 2 * mid - py0
d.rounded_rectangle(s(px0 + 17, uy - 4, px0 + 33, uy), radius=2 * S, fill=CYAN)
layer = layer.resize((W, H), Image.LANCZOS)
im.alpha_composite(layer)

# 4. The hoof stays in front of the microphone.
for y in range(160, 196):
    for x in range(148, 188):
        r, g, b, a = opx[x, y]
        if a and g < r - 5 and r > 70 and b > 90:
            px[x, y] = (r, g, b, a)

# Keep the rounded square's transparent corners.
for y in range(H):
    for x in range(W):
        if opx[x, y][3] == 0:
            px[x, y] = (0, 0, 0, 0)

im.save(out_png)
im.save(out_ico, sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
im.crop((96, 96, 256, 256)).resize((480, 480), Image.LANCZOS).save(preview)
with open(out_rgba, "wb") as f:
    f.write(im.resize((64, 64), Image.LANCZOS).tobytes())
