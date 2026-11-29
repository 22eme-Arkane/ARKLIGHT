"""Pages de l'installeur Windows d'ARKLIGHT LIVE (installer/arklight-live.iss), dans le même
style que celui d'ARKLIGHT : la charte et les conditions d'utilisation à accepter, en RTF, et les
images de l'assistant tirées du logo d'ARKLIGHT (choix de Matthieu : même logo).

Les fonctions de mise en page viennent de l'outil d'ARKLIGHT (tools/rust/installer_pages.py,
dossier voisin), importé tel quel (jamais modifié ni copié) : seuls les textes et le nom
« ARKLIGHT LIVE » sous le logo sont propres à ce dépôt.

    python scripts/installer_pages.py <dossier de sortie>
    → legal-fr.rtf, legal-en.rtf, wizard-*.png, small-*.png ; affiche les chemins en JSON
"""
import importlib.util
import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[1]
ARKLIGHT = ROOT.parent / "ARKLIGHT PC"
LEGAL = ROOT / "installer" / "legal"

spec = importlib.util.spec_from_file_location("arklight_pages", ARKLIGHT / "tools" / "rust" / "installer_pages.py")
pages = importlib.util.module_from_spec(spec)
spec.loader.exec_module(pages)


def large(logo: Image.Image, size: tuple) -> Image.Image:
    """Grande image : celle d'ARKLIGHT (logo dans son halo, faisceau), nommée ARKLIGHT LIVE."""
    w, h = size
    shade = Image.linear_gradient("L").resize(size)
    image = Image.composite(Image.new("RGB", size, pages.BG), Image.new("RGB", size, pages.PANEL), shade)
    cx, cy = w / 2, h * 0.36
    beam = Image.new("L", size, 0)
    ImageDraw.Draw(beam).polygon([(cx - w * 0.08, cy), (cx + w * 0.08, cy), (cx + w * 0.62, h), (cx - w * 0.62, h)], fill=46)
    beam = beam.filter(ImageFilter.GaussianBlur(w * 0.08))
    image = Image.composite(Image.new("RGB", size, pages.ORANGE), image, beam)
    halo_color = Image.composite(Image.new("RGB", size, pages.ORANGE), Image.new("RGB", size, pages.PINK), Image.linear_gradient("L").resize(size))
    glow = Image.new("L", size, 0)
    r = w * 0.46
    ImageDraw.Draw(glow).ellipse((cx - r, cy - r, cx + r, cy + r), fill=96)
    glow = glow.filter(ImageFilter.GaussianBlur(w * 0.14))
    image = Image.composite(halo_color, image, glow)
    side = round(w * 0.56)
    emblem = logo.resize((side, side), Image.LANCZOS)
    image.paste(emblem, (round(cx - side / 2), round(cy - side / 2)), emblem)
    draw = ImageDraw.Draw(image)
    pages._spaced(draw, cx, cy + side / 2 + w * 0.08, "ARKLIGHT", pages._font(round(w * 0.105)), w * 0.018, pages.TEXT)
    pages._spaced(draw, cx, cy + side / 2 + w * 0.22, "LIVE", pages._font(round(w * 0.085)), w * 0.05, pages.ORANGE)
    pages._spaced(draw, cx, cy + side / 2 + w * 0.36, "22eme ARKANE", pages._font(round(w * 0.045)), w * 0.012, pages.TEXT)
    return image


def prepare(out: Path) -> dict:
    out.mkdir(parents=True, exist_ok=True)
    legal = {}
    for lang in pages.LANGUAGES:
        texts = [(LEGAL / lang / f"{doc}.md").read_text(encoding="utf-8") for doc in pages.DOCS]
        legal[lang] = out / f"legal-{lang}.rtf"
        legal[lang].write_text(pages.rtf(texts), encoding="ascii", newline="\n")
    emblem = Image.open(pages.LOGO).convert("RGBA")
    larges, smalls = [], []
    for size in pages.LARGE:
        larges.append(out / f"wizard-{size[0]}.png")
        large(emblem, size).save(larges[-1])
    for side in pages.SMALL:
        smalls.append(out / f"small-{side}.png")
        pages.small(emblem, side).save(smalls[-1])
    return {"legal": {k: str(v) for k, v in legal.items()}, "large": [str(p) for p in larges], "small": [str(p) for p in smalls]}


if __name__ == "__main__":
    print(json.dumps(prepare(Path(sys.argv[1]))))
