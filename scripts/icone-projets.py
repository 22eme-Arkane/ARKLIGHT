"""Icône « Projets » de la barre du bas : le dessin de l'icône Projets de PANDORA
(PANDORA/VS Code/assets/icons/projets.png, dossier et clap blancs sur une tuile bleu nuit),
détouré comme les icônes de la planche (scripts/detourer-icones.py) : traits clairs sur fond
transparent pour l'apparence sombre, traits foncés (#2c2c32) pour l'apparence claire.

    python scripts/icone-projets.py
"""
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT.parent / "PANDORA" / "VS Code" / "assets" / "icons" / "projets.png"
OUT = ROOT / "ui" / "slint" / "icons" / "pandora"
SIZE = 128
DARK_STROKE = (0x2C, 0x2C, 0x32)


def cut(image: Image.Image) -> Image.Image:
    """Garde les pixels clairs du dessin (la tuile bleu nuit devient transparente)."""
    src = image.convert("RGBA")
    out = Image.new("RGBA", src.size, (0, 0, 0, 0))
    px, po = src.load(), out.load()
    w, h = src.size
    for y in range(h):
        for x in range(w):
            r, g, b, a = px[x, y]
            light = min(r, g, b)
            alpha = max(0, min(255, int((light - 110) * 255 / 110)))
            if alpha:
                po[x, y] = (236, 240, 246, alpha * a // 255)
    # recadré sur le dessin, avec une marge, dans un carré
    box = out.getbbox()
    if box:
        out = out.crop(box)
    side = max(out.size)
    square = Image.new("RGBA", (int(side * 1.12), int(side * 1.12)), (0, 0, 0, 0))
    square.paste(out, ((square.width - out.width) // 2, (square.height - out.height) // 2))
    return square.resize((SIZE, SIZE), Image.LANCZOS)


def main():
    icon = cut(Image.open(SOURCE))
    OUT.mkdir(parents=True, exist_ok=True)
    icon.save(OUT / "nav-projects.png")
    dark = Image.new("RGBA", icon.size, DARK_STROKE + (0,))
    dark.putalpha(icon.getchannel("A"))
    dark.save(OUT / "nav-projects-clair.png")
    print(OUT / "nav-projects.png")


if __name__ == "__main__":
    main()
