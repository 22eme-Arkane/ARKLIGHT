"""Validation de la V4 (lumière avancée) : projecteurs matriciels pilotés par la vidéo.

Show : shows/demo-lumiere.json (PAR, 4 lyres, matrice 8×4, 2 tubes Astera Titan 16 pixels, sur
2 univers Art-Net). Le script lance le moteur lui-même (Art-Net vers 127.0.0.1) :

1. Mire de contrôle dans le canvas (`--test-card`) : chaque pixel de la matrice et des tubes doit
   prendre la couleur de sa case de la mire (pixel mapping : canvas réduit relu de la carte
   graphique, moyenne par zone) ; les lyres font un chenillard (une seule allumée à la fois) en
   tournant en cercle (pan / tilt 16 bits), décalées les unes des autres ; deux univers envoyés.
2. Vraie vidéo : les pixels suivent les images du clip (ils changent), la palette est extraite,
   DMX et vidéo sans retard.

    python scripts/validation-v4.py rapport.txt [durée de chaque partie]
"""
import json
import os
import socket
import subprocess
import sys
import threading
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SHOW = os.path.join(ROOT, "shows", "demo-lumiere.json")
OUT = open(sys.argv[1], "w", encoding="utf-8") if len(sys.argv) > 1 else sys.stdout
PART = float(sys.argv[2]) if len(sys.argv) > 2 else 30
ENGINE = os.path.join(ROOT, "target", "release", "arklight-live-engine.exe")
COLS, ROWS = 16, 9
checks = []


def log(msg):
    OUT.write(msg + "\n")
    OUT.flush()
    if OUT is not sys.stdout:
        print(msg, flush=True)


def check(name, ok, detail):
    checks.append(bool(ok))
    log(f"{'OK   ' if ok else 'ÉCHEC'} {name} — {detail}")


def card_color(col, row):
    i = row * COLS + col
    h = ((i * 0.61803398875) % 1.0) * 6.0
    x = 1.0 - abs(h % 2.0 - 1.0)
    r, g, b = [(1, x, 0), (x, 1, 0), (0, 1, x), (0, x, 1), (x, 0, 1), (1, 0, x)][min(int(h), 5)]
    v = 0.35 + 0.65 * ((row + col) % 2)
    return (int(r * v * 255), int(g * v * 255), int(b * v * 255))


def run_engine(extra, seconds, commands=()):
    """Lance le moteur, écoute l'Art-Net et l'état ; renvoie (trames par univers, dernier état)."""
    subprocess.run(["powershell", "-NoProfile", "-Command", "Get-Process arklight-live-engine -ErrorAction SilentlyContinue | Where-Object { $_.Path -like '*ARKLIGHT LIVE?target?*' } | Stop-Process -Force"], capture_output=True)  # moteurs de développement seulement, jamais la version installée
    time.sleep(0.5)
    frames = {}
    stop = [False]

    def artnet():
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        s.bind(("127.0.0.1", 6454))
        s.settimeout(0.5)
        while not stop[0]:
            try:
                d, _ = s.recvfrom(1024)
            except socket.timeout:
                continue
            if d[:8] == b"Art-Net\0" and d[8:10] == b"\x00\x50":
                frames.setdefault(d[14] | (d[15] << 8), []).append((time.perf_counter(), d[18:18 + 512]))

    th = threading.Thread(target=artnet, daemon=True)
    th.start()
    engine = subprocess.Popen([ENGINE, "--show", SHOW, "--output", "window", "--artnet", "127.0.0.1", "--no-web", "--no-osc", "--play"] + extra,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    sock = None
    for _ in range(100):
        try:
            sock = socket.create_connection(("127.0.0.1", 47810), timeout=1)
            break
        except OSError:
            time.sleep(0.1)
    last = {}
    if sock:
        sock.sendall(b'{"cmd":"hello","client":"validation-v4","version":"0","protocol":3}\n')
        for c in commands:
            sock.sendall((json.dumps(c) + "\n").encode())
        buf = b""
        end = time.time() + seconds
        sock.settimeout(0.2)
        while time.time() < end:
            try:
                buf += sock.recv(1 << 20)
            except socket.timeout:
                continue
            *lines, buf = buf.split(b"\n")
            for line in lines:
                if b'"msg":"state"' in line:
                    last = json.loads(line)
        sock.sendall(b'{"cmd":"quit","force":true}\n')
    try:
        engine.wait(timeout=10)
    except subprocess.TimeoutExpired:
        engine.kill()
    stop[0] = True
    th.join(timeout=2)
    return frames, last


show = json.load(open(SHOW, encoding="utf-8"))
fx = {f["id"]: f for f in show["fixtures"]}
log(f"Validation V4 — « {show['name']} » : {len(fx)} projecteurs")

# ── 1. mire de contrôle ──
log(f"\n1. Mire de contrôle dans le canvas ({PART:.0f} s)")
frames, st = run_engine(["--test-card"], PART)
check("Deux univers Art-Net envoyés", set(frames) >= {0, 1}, f"univers {sorted(frames)}, {sum(len(v) for v in frames.values())} trames")
u1 = [d for t, d in frames.get(1, [])][len(frames.get(1, [])) // 2:]  # seconde moitié : image stable
if u1:
    d = u1[-1]
    # matrice 8×4 sur la zone [0, 0.5] × [0, 4/9] : un pixel = une case de la mire
    m = fx["mat1"]
    base = m["address"]  # gradateur à l'adresse, puis RVB de chaque pixel
    bad = []
    for r in range(4):
        for c in range(8):
            o = base + (r * 8 + c) * 3  # base-1 + 1 (gradateur)
            got = tuple(d[o:o + 3])
            exp = card_color(c, r)
            if max(abs(a - b) for a, b in zip(got, exp)) > 24:
                bad.append(f"({c},{r}) {got}≠{exp}")
    check("Matrice 8×4 : chaque pixel prend sa case de la mire", not bad, f"32 pixels, {len(bad)} faux" + (f" ; {bad[:3]}" if bad else "") + f" ; gradateur {d[base - 1]}")
    for tid, row in (("tube1", 5), ("tube2", 6)):
        t = fx[tid]
        o0 = t["address"] - 1
        bad = []
        for c in range(16):
            got = tuple(d[o0 + 3 * c:o0 + 3 * c + 3])
            exp = card_color(c, row)
            if max(abs(a - b) for a, b in zip(got, exp)) > 24:
                bad.append(f"{c}: {got}≠{exp}")
        check(f"{t['name']} (Astera Titan, 16 pixels) : ligne {row + 1} de la mire", not bad, f"{len(bad)} pixel(s) faux" + (f" ; {bad[:3]}" if bad else ""))
else:
    check("Univers 1 reçu", False, "aucune trame")

# lyres : chenillard (une seule allumée), cercle, décalage
u0 = [d for t, d in frames.get(0, [])]
lyres = [fx[f"lyre{i + 1}"]["address"] - 1 for i in range(4)]
# la première trame peut partir juste avant le début de la lecture (arrêt complet : tout à zéro) ;
# on analyse à partir de la première trame jouée
while u0 and not any(u0[0][a:a + 4] != b"\0\0\0\0" for a in lyres):
    u0.pop(0)
if u0:
    one_on = sum(1 for d in u0 if sum(1 for a in lyres if d[a + 5] > 0) == 1)
    check("Lyres : chenillard, une seule allumée à la fois", one_on >= 0.95 * len(u0), f"{one_on}/{len(u0)} trames")
    radius_bad = 0
    phases = []
    for d in u0[::5]:
        pos = []
        for a in lyres:
            pan = ((d[a] << 8) | d[a + 1]) / 65535
            tilt = ((d[a + 2] << 8) | d[a + 3]) / 65535
            pos.append((pan, tilt))
            if abs(((pan - 0.5) ** 2 + (tilt - 0.4) ** 2) ** 0.5 - 0.2) > 0.01:
                radius_bad += 1
        phases.append(pos)
    moved = len(phases) > 2 and phases[0][0] != phases[-1][0]
    apart = all(len({(round(p, 2), round(t, 2)) for p, t in pos}) == 4 for pos in phases)
    check("Lyres : cercle de rayon 0,2 autour de (0,5 ; 0,4), en mouvement", radius_bad == 0 and moved, f"{len(phases) * 4} positions, {radius_bad} hors du cercle")
    check("Lyres : décalées les unes des autres (spread)", apart, "4 positions distinctes à chaque instant" if apart else "positions confondues")
d_state, v_state = st.get("dmx", {}), st.get("video", {})
check("DMX sans retard (mire)", d_state.get("late_ticks", 1) == 0 and d_state.get("send_errors", 1) == 0, f"{d_state.get('rate', 0):.1f} Hz, univers {d_state.get('universes')}")
check("État des projecteurs pour le plan", len(d_state.get("fixtures", [])) == len(fx), f"{len(d_state.get('fixtures', []))} projecteurs dans l'état")

# ── 2. vraie vidéo ──
log(f"\n2. Vraie vidéo ({PART:.0f} s)")
# case vidéo de la grille sur V1 : le clip joue en continu (la timeline a des passages sans vidéo) ;
# les pistes lumière restent sur la timeline (cue de pixel mapping)
frames, st = run_engine([], PART, [{"cmd": "action", "action": {"type": "set_quantize", "quantize": "none"}}, {"cmd": "action", "action": {"type": "launch_slot", "slot": "g1"}}])
u1 = [d for t, d in frames.get(1, [])]
if u1:
    m0 = fx["mat1"]["address"]
    samples = {tuple(d[m0:m0 + 96]) for d in u1[len(u1) // 4::10]}
    check("Matrice : les pixels suivent les images du clip", len(samples) > 5, f"{len(samples)} états différents de la matrice")
    lit = sum(1 for d in u1 if max(d[m0:m0 + 96]) > 20)
    check("Matrice allumée par la vidéo", lit > 0.5 * len(u1), f"{lit}/{len(u1)} trames")
pal = st.get("palette", [])
check("Palette extraite de la vidéo", len(pal) == 5 and any(max(c) > 0.1 for c in pal), " · ".join("#%02x%02x%02x" % tuple(int(v * 255) for v in c) for c in pal))
d_state, v_state = st.get("dmx", {}), st.get("video", {})
check("DMX régulier", d_state.get("late_ticks", 1) == 0 and d_state.get("send_errors", 1) == 0, f"{d_state.get('rate', 0):.1f} Hz, {d_state.get('late_ticks')} en retard")
check("Vidéo sans image en retard", v_state.get("running") and v_state.get("late_frames", 1) == 0, f"{v_state.get('fps', 0):.0f} i/s, {v_state.get('late_frames')} en retard")

log(f"\nRÉSULTAT : {'VALIDÉ' if all(checks) else 'À EXAMINER'} ({sum(checks)}/{len(checks)})")
