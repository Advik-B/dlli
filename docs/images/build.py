"""Turns raw dlli screenshots into the README's images.

    uv run --no-project --with pillow python docs/images/build.py <shots>

<shots> holds full-size PNGs of dlli's windows, all taken at the same size
for the theme-*.png trio. Each <name>.png becomes docs/images/<name>.webp,
scaled down with rounded corners, and theme-light/dark/phosphor.png are
also cut into diagonal slices for themes.webp.
"""

import sys
from pathlib import Path

from PIL import Image, ImageDraw

WIDTH = 1600
RADIUS = 14
OUT = Path(__file__).resolve().parent
# left to right: dark goes last, onto the emptier right side, as every other
# screenshot shows it anyway
THEMES = ["light", "phosphor", "dark"]


def rounded(img: Image.Image) -> Image.Image:
    # the shots are screen copies, so a window's corners still show
    # whatever was behind them
    img = img.convert("RGBA")
    mask = Image.new("L", img.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, img.width - 1, img.height - 1), RADIUS, fill=255)
    img.putalpha(mask)
    return img


def scaled(img: Image.Image) -> Image.Image:
    if img.width <= WIDTH:
        return img
    return img.resize((WIDTH, round(img.height * WIDTH / img.width)), Image.LANCZOS)


def save(img: Image.Image, name: str) -> None:
    path = OUT / f"{name}.webp"
    rounded(scaled(img)).save(path, lossless=True, method=6)
    print(f"{path.name}  {img.width}x{img.height}  {path.stat().st_size // 1024} KB")


def slices(shots: list[Image.Image]) -> Image.Image:
    w, h = shots[0].size
    # where each cut crosses the top and the bottom edge, as in
    # catppuccin's previews: leaning left as it goes down
    top = [0, 0.42 * w, 0.75 * w, w]
    bottom = [0, 0.25 * w, 0.58 * w, w]
    out = Image.new("RGB", (w, h))
    for i, shot in enumerate(shots):
        mask = Image.new("L", (w, h), 0)
        poly = [(top[i], 0), (top[i + 1], 0), (bottom[i + 1], h), (bottom[i], h)]
        ImageDraw.Draw(mask).polygon(poly, fill=255)
        out.paste(shot.convert("RGB"), (0, 0), mask)
    return out


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    src = Path(sys.argv[1])
    for png in sorted(src.glob("*.png")):
        save(Image.open(png), png.stem)
    shots = [Image.open(src / f"theme-{t}.png") for t in THEMES]
    if len({s.size for s in shots}) != 1:
        sys.exit("the theme-*.png shots must be the same size")
    save(slices(shots), "themes")


if __name__ == "__main__":
    main()
