"""Validation de la V3 (mapping) sans vidéoprojecteur.

1. Rendu de contrôle : le moteur passe la mire de contrôle du canvas par chaque sortie du show
   (`--mapping-test`) ; le script recalcule indépendamment (en Python) où chaque case de la mire
   doit arriver sur la sortie (perspective des 4 coins, courbe de la grille) et vérifie la couleur
   des pixels ; il vérifie aussi les masques (noir) et le fond (noir).
2. Essai en direct : le moteur joue le show avec toutes ses sorties en fenêtres pendant
   `durée` secondes (mire de calage allumée puis éteinte) : sorties ouvertes, cadence, aucune
   image en retard, DMX régulier.

    python scripts/validation-v3.py shows/demo-mapping.json rapport.txt [durée]
"""
import json
import os
import socket
import subprocess
import sys
import tempfile
import time

from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SHOW = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "shows", "demo-mapping.json")
OUT = open(sys.argv[2], "w", encoding="utf-8") if len(sys.argv) > 2 else sys.stdout
DURATION = float(sys.argv[3]) if len(sys.argv) > 3 else 120
ENGINE = os.path.join(ROOT, "target", "release", "arklight-live-engine.exe")
COLS, ROWS = 16, 9  # mire de contrôle (engine/src/video/output.rs)
checks = []


def log(msg):
    OUT.write(msg + "\n")
    OUT.flush()
    if OUT is not sys.stdout:
        print(msg, flush=True)


def check(name, ok, detail):
    checks.append(ok)
    log(f"{'OK   ' if ok else 'ÉCHEC'} {name} — {detail}")


def card_color(col, row):
    i = row * COLS + col
    h = ((i * 0.61803398875) % 1.0) * 6.0
    x = 1.0 - abs(h % 2.0 - 1.0)
    r, g, b = [(1, x, 0), (x, 1, 0), (0, 1, x), (0, x, 1), (x, 0, 1), (1, 0, x)][min(int(h), 5)]
    v = 0.35 + 0.65 * ((row + col) % 2)
    return (int(r * v * 255), int(g * v * 255), int(b * v * 255))


def homography(p):
    (x0, y0), (x1, y1), (x2, y2), (x3, y3) = p
    dx1, dx2, dx3 = x1 - x2, x3 - x2, x0 - x1 + x2 - x3
    dy1, dy2, dy3 = y1 - y2, y3 - y2, y0 - y1 + y2 - y3
    if abs(dx3) < 1e-12 and abs(dy3) < 1e-12:
        g = h = 0.0
    else:
        det = dx1 * dy2 - dx2 * dy1
        g = (dx3 * dy2 - dx2 * dy3) / det
        h = (dx1 * dy3 - dx3 * dy1) / det
    return [x1 - x0 + g * x1, x3 - x0 + h * x3, x0, y1 - y0 + g * y1, y3 - y0 + h * y3, y0, g, h, 1.0]


def grid_map(cols, rows, pts, u, v):
    def inside(c, r):
        return pts[r * cols + c]

    def col(c, r):
        if c < 0:
            a, b = inside(0, r), inside(1, r)
            return [2 * a[0] - b[0], 2 * a[1] - b[1]]
        if c > cols - 1:
            a, b = inside(cols - 1, r), inside(cols - 2, r)
            return [2 * a[0] - b[0], 2 * a[1] - b[1]]
        return inside(c, r)

    def at(c, r):
        if r < 0:
            a, b = col(c, 0), col(c, 1)
            return [2 * a[0] - b[0], 2 * a[1] - b[1]]
        if r > rows - 1:
            a, b = col(c, rows - 1), col(c, rows - 2)
            return [2 * a[0] - b[0], 2 * a[1] - b[1]]
        return col(c, r)

    def cr(p0, p1, p2, p3, t):
        return 0.5 * ((2 * p1) + (-p0 + p2) * t + (2 * p0 - 5 * p1 + 4 * p2 - p3) * t * t + (-p0 + 3 * p1 - 3 * p2 + p3) * t ** 3)

    fu, fv = min(max(u, 0), 1) * (cols - 1), min(max(v, 0), 1) * (rows - 1)
    c0, r0 = min(int(fu), cols - 2), min(int(fv), rows - 2)
    tu, tv = fu - c0, fv - r0
    rowvals = [[cr(at(c0 - 1, r)[d], at(c0, r)[d], at(c0 + 1, r)[d], at(c0 + 2, r)[d], tu) for d in range(2)] for r in range(r0 - 1, r0 + 3)]
    return [cr(rowvals[0][d], rowvals[1][d], rowvals[2][d], rowvals[3][d], tv) for d in range(2)]


def warp_map(warp, u, v):
    if warp["type"] == "corners":
        m = homography(warp["points"])
        w = m[6] * u + m[7] * v + m[8]
        return [(m[0] * u + m[1] * v + m[2]) / w, (m[3] * u + m[4] * v + m[5]) / w]
    return grid_map(warp["cols"], warp["rows"], warp["points"], u, v)


def in_polygon(x, y, pts):
    inside = False
    for i in range(len(pts)):
        (ax, ay), (bx, by) = pts[i], pts[(i + 1) % len(pts)]
        if (ay <= y < by) or (by <= y < ay):
            if x < ax + (y - ay) / (by - ay) * (bx - ax):
                inside = not inside
    return inside


show = json.load(open(SHOW, encoding="utf-8"))
mapping = show.get("mapping", {})
log(f"Validation V3 — mapping de « {show['name']} » : {len(mapping.get('outputs', []))} sortie(s)")

# ── 1. rendu de contrôle ──
tmp = tempfile.mkdtemp(prefix="arklight-v3-")
res = subprocess.run([ENGINE, "--show", SHOW, "--mapping-test", tmp], capture_output=True, text=True, encoding="utf-8", errors="replace")
check("Rendu de contrôle de chaque sortie", res.returncode == 0, res.stdout.strip().splitlines()[-1] if res.stdout.strip() else res.stderr.strip()[:200])
for o in mapping.get("outputs", []):
    path = os.path.join(tmp, f"{o['id']}.png")
    if not os.path.exists(path):
        check(f"Sortie « {o['name']} »", False, "image absente")
        continue
    img = Image.open(path).convert("RGB")
    W, H = img.size
    masks = [m for m in o.get("masks", []) if m.get("enabled", True)]

    def hidden(x, y):
        return any(in_polygon(x, y, m["points"]) != m.get("invert", False) for m in masks)

    good = bad = 0
    worst = []
    covered = []  # points des surfaces (pour le contrôle du fond)
    surfaces = [s for s in o.get("surfaces", []) if s.get("enabled", True)]
    for s in surfaces:
        sx, sy, sw, sh = s.get("source", [0, 0, 1, 1])
        for row in range(ROWS):
            for col in range(COLS):
                cx, cy = (col + 0.5) / COLS, (row + 0.5) / ROWS
                u, v = (cx - sx) / sw, (cy - sy) / sh
                if not (0.03 < u < 0.97 and 0.03 < v < 0.97):
                    continue
                x, y = warp_map(s["warp"], u, v)
                covered.append((x, y))
                px = img.getpixel((min(int(x * W), W - 1), min(int(y * H), H - 1)))
                expected = (0, 0, 0) if hidden(x, y) else tuple(int(c * s.get("opacity", 1.0)) for c in card_color(col, row))
                if max(abs(a - b) for a, b in zip(px, expected)) <= 14:
                    good += 1
                else:
                    bad += 1
                    worst.append(f"{s['name']} case ({col},{row}) → ({x:.3f},{y:.3f}) : {px} au lieu de {expected}")
    check(f"« {o['name']} » : chaque case du canvas à sa place", bad == 0 and good > 0, f"{good} points justes, {bad} faux" + (f" ; {worst[:2]}" if worst else ""))
    # fond : points éloignés de toute surface → noirs
    bg_bad = bg = 0
    for yy in range(5, 100, 10):
        for xx in range(5, 100, 10):
            x, y = xx / 100, yy / 100
            if any(abs(x - a) < 0.08 and abs(y - b) < 0.08 for a, b in covered):
                continue
            bg += 1
            if max(img.getpixel((int(x * W), int(y * H)))) > 10:
                bg_bad += 1
    check(f"« {o['name']} » : fond noir hors des surfaces", bg_bad == 0, f"{bg} points, {bg_bad} allumés")
    if masks:
        inside = [(x, y) for x, y in covered if hidden(x, y)]
        lit = sum(1 for x, y in inside if max(img.getpixel((min(int(x * W), W - 1), min(int(y * H), H - 1)))) > 10)
        check(f"« {o['name']} » : masques", len(inside) > 0 and lit == 0, f"{len(inside)} points masqués, {lit} allumés")

# ── 2. essai en direct ──
subprocess.run(["powershell", "-NoProfile", "-Command", "Get-Process arklight-live-engine -ErrorAction SilentlyContinue | Where-Object { $_.Path -like '*ARKLIGHT LIVE?target?*' } | Stop-Process -Force"], capture_output=True)  # moteurs de développement seulement, jamais la version installée
log(f"\nEssai en direct : {DURATION:.0f} s, toutes les sorties en fenêtres")
engine = subprocess.Popen([ENGINE, "--show", SHOW, "--output", "window", "--artnet", "127.0.0.1", "--no-web", "--no-osc", "--play"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
sock = None
for _ in range(100):
    try:
        sock = socket.create_connection(("127.0.0.1", 47810), timeout=1)
        break
    except OSError:
        time.sleep(0.1)
buf = b""


def pause(seconds):
    """Attend en lisant l'état (un client qui ne lit plus est déconnecté par le moteur)."""
    global buf
    end = time.time() + seconds
    sock.settimeout(0.2)
    while time.time() < end:
        try:
            buf += sock.recv(1 << 20)
        except socket.timeout:
            pass
        buf = buf[buf.rfind(b"\n") + 1:]


def state():
    global buf
    sock.sendall(b'{"cmd":"get_state"}\n')
    end = time.time() + 2
    while time.time() < end:
        buf += sock.recv(1 << 20)
        *lines, buf = buf.split(b"\n")
        for line in reversed(lines):
            m = json.loads(line)
            if m.get("msg") == "state":
                return m
    return {}


if sock is None:
    check("Moteur joignable", False, "pas de réponse")
else:
    sock.sendall(b'{"cmd":"hello","client":"validation-v3","version":"0","protocol":3}\n')
    # fenêtres de sortie : annoncées quand la carte graphique est prête (quelques secondes ;
    # davantage si l'ordinateur est chargé), jusqu'à 15 s
    st, outputs = {}, ""
    for _ in range(30):
        pause(0.5)
        st = state()
        outputs = st.get("video", {}).get("output", "")
        if outputs:
            break
    check("Une fenêtre par sortie du mapping", all(o["name"] in outputs for o in mapping.get("outputs", [])), outputs)
    sock.sendall(b'{"cmd":"action","action":{"type":"set_test_pattern","on":true}}\n')
    pause(DURATION / 2)
    st = state()
    check("Mire de calage allumée", st.get("video", {}).get("test_pattern") is True, "")
    sock.sendall(b'{"cmd":"action","action":{"type":"set_test_pattern","on":false}}\n')
    pause(DURATION / 2)
    st = state()
    v, d = st.get("video", {}), st.get("dmx", {})
    check("Sorties à cadence d'écran, aucune image en retard", v.get("running") and v.get("fps", 0) >= 50 and v.get("late_frames", 1) == 0 and not v.get("hidden"),
          f"{v.get('fps', 0):.0f} i/s, {v.get('frames')} images, {v.get('late_frames')} en retard, couches {v.get('layers')}")
    check("DMX régulier pendant le mapping", d.get("late_ticks", 1) == 0 and d.get("send_errors", 1) == 0, f"{d.get('rate', 0):.1f} Hz, {d.get('late_ticks')} en retard")
    sock.sendall(b'{"cmd":"quit","force":true}\n')
try:
    engine.wait(timeout=10)
except subprocess.TimeoutExpired:
    engine.kill()

log(f"\nRÉSULTAT : {'VALIDÉ' if all(checks) else 'À EXAMINER'} ({sum(1 for c in checks if c)}/{len(checks)})")
