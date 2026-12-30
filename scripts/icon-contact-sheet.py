"""Build a labelled contact sheet of icons/*.png for design review."""
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "icons"
OUT = ROOT / "_smoke" / "icons-contact.png"

files = sorted(ICONS.glob("*.png"))
cols, cell = 7, 150
rows = (len(files) + cols - 1) // cols
sheet = Image.new("RGB", (cols * cell, rows * (cell + 24)), (120, 140, 170))
draw = ImageDraw.Draw(sheet)
for i, f in enumerate(files):
    im = Image.open(f).convert("RGBA").resize((120, 120))
    x, y = (i % cols) * cell + 15, (i // cols) * (cell + 24) + 10
    sheet.paste(im, (x, y), im)
    draw.text((x, y + 123), str(i), fill=(255, 255, 255))
OUT.parent.mkdir(exist_ok=True)
sheet.save(OUT)
for i, f in enumerate(files):
    print(i, f.name)
