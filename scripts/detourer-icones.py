"""Détoure les icônes de la planche PANDORA (docs/design/pandora/planche_icones.png) pour l'interface.

Chaque case de la planche (6 × 5) est recadrée au plus juste, le fond sombre devient transparent
(la transparence suit la luminosité du trait : les lueurs douces sont gardées), puis l'icône est
enregistrée en 128 × 128 dans ui/slint/icons/pandora/ en deux versions :
- `<nom>.png` : telle quelle (traits clairs), pour l'apparence Resolve (sombre) ;
- `<nom>-clair.png` : traits gris foncés, accents de couleur gardés, pour l'apparence Studio clair.

    python scripts/detourer-icones.py
"""
import os

import numpy as np
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BOARD = os.path.join(ROOT, "docs", "design", "pandora", "planche_icones.png")
OUT = os.path.join(ROOT, "ui", "slint", "icons", "pandora")
SIZE = 128
# cases de la planche, ligne par ligne (libellés de la planche → noms des icônes)
NAMES = [
    ["nav-media", "nav-timeline", "nav-live", "nav-sequencer", "nav-lighting", "nav-mapping"],
    ["nav-simulator", "nav-outputs", "nav-settings", "nav-appearance", "engine", "dmx-network"],
    ["play", "pause", "stop", "tap", "bpm", "blackout"],
    ["video-track", "light-track", "audio-track", "mute", "solo", "lock"],
    ["optimized-media", "proxy-media", "light-cue", "video-clip", "undo", "fullscreen"],
]
# bandes des icônes (au-dessus des libellés), mesurées sur la planche
ROWS = [(115, 334), (516, 729), (913, 1131), (1307, 1510), (1685, 1895)]
INK = np.array([44, 44, 50], dtype=float)  # traits en apparence claire


def cut(cell):
    rgb = cell.astype(float)
    border = np.concatenate([rgb[:4].reshape(-1, 3), rgb[-4:].reshape(-1, 3), rgb[:, :4].reshape(-1, 3), rgb[:, -4:].reshape(-1, 3)])
    bg = np.median(border, axis=0)
    lum = rgb.max(axis=2)
    a = np.clip((lum - bg.max() - 6) / (215 - bg.max()), 0, 1)
    # couleur du trait : on retire la part de fond (couleur « non prémultipliée »)
    with np.errstate(divide="ignore", invalid="ignore"):
        fg = (rgb - bg * (1 - a[..., None])) / np.maximum(a[..., None], 1e-3)
    fg = np.clip(fg, 0, 255)
    return fg, a


def tight(a, pad):
    ys, xs = np.where(a > 0.08)
    if len(xs) == 0:
        return 0, 0, a.shape[1], a.shape[0]
    x0, x1, y0, y1 = xs.min(), xs.max() + 1, ys.min(), ys.max() + 1
    side = max(x1 - x0, y1 - y0) + 2 * pad
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    return int(cx - side / 2), int(cy - side / 2), int(cx + side / 2), int(cy + side / 2)


def main():
    board = np.asarray(Image.open(BOARD).convert("RGB"))
    os.makedirs(OUT, exist_ok=True)
    width = board.shape[1] / 6
    done = []
    for r, (y0, y1) in enumerate(ROWS):
        for c, name in enumerate(NAMES[r]):
            x0, x1 = int(c * width), int((c + 1) * width)
            cell = board[max(0, y0 - 30):y1 + 30, x0:x1]
            fg, a = cut(cell)
            bx0, by0, bx1, by1 = tight(a, 10)
            # recadrage carré (complété en transparent si besoin)
            h, w = a.shape
            canvas = np.zeros((by1 - by0, bx1 - bx0, 4), dtype=float)
            sx0, sy0, sx1, sy1 = max(bx0, 0), max(by0, 0), min(bx1, w), min(by1, h)
            canvas[sy0 - by0:sy1 - by0, sx0 - bx0:sx1 - bx0, :3] = fg[sy0:sy1, sx0:sx1]
            canvas[sy0 - by0:sy1 - by0, sx0 - bx0:sx1 - bx0, 3] = a[sy0:sy1, sx0:sx1]
            dark = canvas.copy()
            # version claire : les traits gris deviennent foncés, les accents de couleur restent
            rgb = canvas[..., :3]
            sat = (rgb.max(axis=2) - rgb.min(axis=2)) / np.maximum(rgb.max(axis=2), 1)
            gray = sat < 0.28
            light = canvas.copy()
            light[gray, :3] = INK
            for out, suffix in ((dark, ""), (light, "-clair")):
                img = Image.fromarray(np.dstack([out[..., :3], out[..., 3] * 255]).astype(np.uint8), "RGBA")
                img = img.resize((SIZE, SIZE), Image.LANCZOS)
                img.save(os.path.join(OUT, f"{name}{suffix}.png"))
            done.append(name)
    print(f"{len(done)} icônes détourées dans {OUT}")


if __name__ == "__main__":
    main()
