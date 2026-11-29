"""Validation de la V2 : un set improvisé de 30 minutes depuis la grille live.

Le moteur joue le morceau de démo (qui porte une grille de 5 scènes) et envoie l'Art-Net sur
127.0.0.1 ; la tablette et l'OSC restent sur la boucle locale :

    arklight-live-engine --show shows/demo-morceau.json --artnet 127.0.0.1 --output window \\
        --web 127.0.0.1:47811 --osc 127.0.0.1:8000
    python scripts/validation-v2.py 1800 essais/validation-v2.txt

Le script improvise comme un opérateur (tirage reproductible) : lancements de scènes (la moitié
par OSC, comme TouchOSC) et de cases, arrêts, retours à la timeline, changements de
quantification et de tempo (dont tap tempo), masters, strobe et flash maintenus, noir, et deux
passages enregistrés dans la timeline. Il écoute le DMX réellement envoyé (PAR Astera AX9 en
DIM RGB, adresse 1) et vérifie :

- chaque lancement de scène part pile sur la division de la quantification, avec le bon état
  lumière, au plus une trame DMX après la division ;
- les masters, le strobe, le flash et le noir agissent sur le DMX ;
- les passages enregistrés se retrouvent en blocs dans la timeline ;
- le moteur tient : DMX régulier, aucune image vidéo en retard, horloge qui ne recule jamais,
  pas de trou dans l'Art-Net, mémoire stable.
"""
import json
import os
import random
import socket
import struct
import subprocess
import sys
import threading
import time

DURATION = float(sys.argv[1]) if len(sys.argv) > 1 else 1800
OUT = open(sys.argv[2], "w", encoding="utf-8") if len(sys.argv) > 2 else sys.stdout
rng = random.Random(2026)
t0 = time.perf_counter()


def log(msg):
    line = f"[{(time.perf_counter() - t0) / 60:6.2f} min] {msg}"
    OUT.write(line + "\n")
    OUT.flush()
    if OUT is not sys.stdout:
        print(line, flush=True)


# ── DMX reçu ──
frames = []  # (heure, gradateur, r, g, b)
sequences = []  # numéro de séquence Art-Net de chaque trame (1 à 255) : trames perdues
stop = False


def artnet():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", 6454))
    s.settimeout(0.5)
    while not stop:
        try:
            d, _ = s.recvfrom(1024)
        except socket.timeout:
            continue
        if d[:8] == b"Art-Net\0" and d[8:10] == b"\x00\x50" and len(d) >= 22:
            frames.append((time.perf_counter(), d[18], d[19], d[20], d[21]))
            sequences.append(d[12])


threading.Thread(target=artnet, daemon=True).start()

# ── mémoire du moteur ──
mem = []


def memory():
    while not stop:
        try:
            out = subprocess.run(["powershell", "-NoProfile", "-Command", "(Get-Process arklight-live-engine -ErrorAction Stop | Select-Object -First 1).PrivateMemorySize64"],
                                 capture_output=True, text=True, timeout=15).stdout.strip()
            mem.append((time.perf_counter(), int(out) / 1048576))
        except Exception:
            pass
        for _ in range(60):
            if stop:
                return
            time.sleep(0.5)


threading.Thread(target=memory, daemon=True).start()

# ── liaison avec le moteur ──
sock = socket.create_connection(("127.0.0.1", 47810), timeout=3)
states = []  # (heure, temps, état)
shows = []
lock = threading.Lock()


def reader():
    buf = b""
    sock.settimeout(1.0)
    while not stop:
        try:
            c = sock.recv(1 << 20)
        except socket.timeout:
            continue
        except OSError:
            return
        if not c:
            return
        buf += c
        *lines, buf = buf.split(b"\n")
        for line in lines:
            if not line.strip():
                continue
            m = json.loads(line)
            with lock:
                if m["msg"] == "state":
                    states.append((time.perf_counter(), m["beats"], m))
                elif m["msg"] == "show":
                    shows.append(m["show"])


threading.Thread(target=reader, daemon=True).start()


def send(o):
    sock.sendall((json.dumps(o) + "\n").encode())


def act(**a):
    send({"cmd": "action", "action": a})


udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)


def osc(address, value=None):
    def pad(b):
        b += b"\0"
        return b + b"\0" * (-len(b) % 4)
    data = pad(address.encode()) + (pad(b",") if value is None else pad(b",f") + struct.pack(">f", value))
    udp.sendto(data, ("127.0.0.1", 8000))


def last():
    with lock:
        return states[-1] if states else (time.perf_counter(), 0.0, {})


def fresh_state(after):
    """Premier état reçu après l'instant `after` (attend au plus 1 s)."""
    end = time.perf_counter() + 1.0
    while time.perf_counter() < end:
        st = last()
        if st[0] > after + 0.04:
            return st
        time.sleep(0.01)
    return last()


def wait_beat(beat, limit=30.0):
    end = time.perf_counter() + limit
    while time.perf_counter() < end:
        if last()[1] >= beat:
            return True
        time.sleep(0.005)
    return False


def wait_beats(n):
    wait_beat(last()[1] + n)


def beat_at(t, table):
    """Temps musical à l'heure `t` (interpolé entre les états reçus)."""
    lo, hi = 0, len(table) - 1
    if hi < 1:
        return table[0][1] if table else 0.0
    while lo < hi - 1:
        mid = (lo + hi) // 2
        if table[mid][0] <= t:
            lo = mid
        else:
            hi = mid
    (ta, ba), (tb, bb) = table[lo], table[hi]
    if t <= ta:
        return ba
    return ba + (bb - ba) * (t - ta) / max(tb - ta, 1e-9)


def time_at(beat, table):
    lo, hi = 0, len(table) - 1
    while lo < hi - 1:
        mid = (lo + hi) // 2
        if table[mid][1] <= beat:
            lo = mid
        else:
            hi = mid
    (ta, ba), (tb, bb) = table[lo], table[hi]
    return ta + (tb - ta) * (beat - ba) / max(bb - ba, 1e-9)


# ── scènes de la démo : ce que le PAR doit montrer juste après le lancement ──
SCENES = ["s1", "s2", "s3", "s4", "s5"]
EXPECT = {
    # le bleu nuit entre en fondu sur 4 temps
    "s1": ("bleu nuit en fondu", lambda d, r, g, b: d <= 155 and (r, g, b) == (42, 77, 255)),
    "s2": ("strobe blanc", lambda d, r, g, b: (r, g, b) == (255, 255, 255)),
    "s3": ("rouge du pattern, pas 1", lambda d, r, g, b: d == 255 and (r, g, b) == (255, 42, 42)),
    "s4": ("cyan 40 %", lambda d, r, g, b: abs(d - 102) <= 2 and (r, g, b) == (0, 212, 255)),
    "s5": ("ambre 50 %", lambda d, r, g, b: abs(d - 128) <= 2 and (r, g, b) == (255, 138, 0)),
}
# fenêtre vérifiée après le lancement (en temps) : le pas 1 du pattern dure 1/4 de temps
WINDOW = {"s3": 0.2}

launches = []  # (scène, temps de départ, quantification, par OSC, même scène qu'avant)
lost_launches = []  # lancements jamais vus par le moteur
# case de L1 de chaque scène (repère du lancement dans l'état)
L1_SLOT = {"s1": "g2", "s2": "g3", "s3": "g7", "s4": "g9", "s5": "g11"}
holds = []  # (quoi, début, fin) en heure
master_checks = []  # (début, fin, niveau attendu, couleur attendue)
recordings = []  # (début, fin) en temps
counts = {}


def count(k):
    counts[k] = counts.get(k, 0) + 1


# ── départ ──
send({"cmd": "hello", "client": "validation-v2", "version": "0", "protocol": 3})
act(type="set_clock_source", source="internal")
act(type="stop")
act(type="return_to_timeline")
act(type="set_master", master="video", value=1.0)
act(type="set_master", master="light", value=1.0)
act(type="set_blackout", on=False)
act(type="set_bpm", bpm=124)
act(type="set_quantize", quantize="bar")
time.sleep(0.5)
act(type="play")
log(f"Set improvisé de {DURATION / 60:.0f} min depuis la grille live (tirage reproductible)")
quantize = "bar"
current = None
# premier enregistrement (8e minute ; ARKLIGHT_FIRST_RECORD en secondes pour un essai court)
next_record = float(os.environ.get("ARKLIGHT_FIRST_RECORD", 8 * 60))
recording_since = None
end_at = t0 + DURATION
next_report = t0 + 300

while time.perf_counter() < end_at:
    now = time.perf_counter()
    if now >= next_report:
        next_report += 300
        st = last()[2]
        d, v = st.get("dmx", {}), st.get("video", {})
        log(f"{st.get('bar', 0):03}.{st.get('beat', 0)} {st.get('bpm', 0):.1f} BPM · {len(launches)} scènes lancées · DMX {d.get('rate', 0):.1f} Hz, {d.get('late_ticks')} en retard · vidéo {v.get('fps', 0):.0f} i/s, {v.get('late_frames')} en retard")

    # enregistrement : deux passages de 16 mesures environ
    elapsed = now - t0
    if recording_since is None and elapsed >= next_record and len(recordings) < 2:
        act(type="set_record", on=True)
        st = fresh_state(time.perf_counter())
        recording_since = st[2]["live"]["record_start"]
        log(f"enregistrement à partir du temps {recording_since:.1f}")
        next_record += 12 * 60
    elif recording_since is not None and last()[1] - recording_since >= 64:
        act(type="set_record", on=False)
        st = fresh_state(time.perf_counter())
        recordings.append((recording_since, st[1]))
        log(f"enregistrement arrêté au temps {st[1]:.1f}")
        recording_since = None

    choice = rng.random()
    if choice < 0.50:
        # lancement d'une scène, par l'interface ou par OSC
        scene = rng.choice(SCENES)
        by_osc = rng.random() < 0.5
        before = time.perf_counter()
        sent_beat = last()[1]
        if by_osc:
            osc(f"/arklight/scene/{SCENES.index(scene) + 1}", 1.0)
            osc(f"/arklight/scene/{SCENES.index(scene) + 1}", 0.0)
        else:
            act(type="launch_scene", scene=scene)
        # attendre que le moteur ait pris le lancement en compte (l'OSC arrive par un autre
        # chemin que l'état : sans cela, on risque de lire l'état d'avant le lancement)
        at = None
        deadline = time.perf_counter() + 1.5
        while at is None and time.perf_counter() < deadline:
            st = fresh_state(before)
            before = st[0]
            l1 = next((t for t in st[2]["live"]["tracks"] if t["track"] == "L1"), None)
            if l1 is None:
                continue
            slot = L1_SLOT[scene]
            if l1["next"] and l1["next"].get("slot") == slot:
                at = l1["next_at"]
            elif l1["playing"].get("slot") == slot and l1.get("since", -1) >= sent_beat - 1e-6:
                # lancement immédiat (quantification « aucune ») : instant réel de départ
                at = l1["since"]
        if at is None:
            lost_launches.append((scene, sent_beat, by_osc))
            continue
        launches.append((scene, at, quantize, by_osc, scene == current))
        current = scene
        count("scène (OSC)" if by_osc else "scène")
        wait_beat(at + 1.2)
        wait_beats(rng.choice([2, 4, 4, 8, 8, 12]))
    elif choice < 0.60:
        slot = rng.choice(["g1", "g5", "g6", "g10", "g9", "g11", "g3"])
        act(type="launch_slot", slot=slot)
        current = None
        count("case")
        wait_beats(rng.choice([4, 8]))
    elif choice < 0.64:
        act(type="stop_track", track=rng.choice(["V1", "V2", "L2"]))
        current = None
        count("arrêt de piste")
        wait_beats(4)
    elif choice < 0.68:
        act(type="return_to_timeline")
        current = None
        count("retour à la timeline")
        wait_beats(8)
    elif choice < 0.72:
        quantize = rng.choice(["beat", "bar", "bar", "four_bars", "none"])
        act(type="set_quantize", quantize=quantize)
        count("quantification")
        time.sleep(0.2)
    elif choice < 0.78:
        if rng.random() < 0.3:
            # tap tempo : 4 appuis
            bpm = rng.choice([118, 122, 126, 130])
            for _ in range(4):
                act(type="tap")
                time.sleep(60 / bpm)
            count("tap tempo")
        else:
            act(type="set_bpm", bpm=rng.choice([110, 118, 124, 128, 132, 135]))
            count("tempo")
        wait_beats(2)
    elif choice < 0.84:
        what = rng.choice(["flash", "strobe"])
        dur = 0.6 if what == "flash" else 1.2
        if rng.random() < 0.5:
            osc(f"/arklight/{what}", 1.0)
        else:
            act(type=f"set_{what}", on=True)
        start = time.perf_counter()
        time.sleep(dur)
        act(type=f"set_{what}", on=False)
        holds.append((what, start, time.perf_counter()))
        count(what)
        wait_beats(2)
    elif choice < 0.90:
        # master lumière à moitié sur une scène fixe (bleu nuit)
        act(type="set_quantize", quantize="none")
        act(type="launch_scene", scene="s1")
        time.sleep(0.1)
        wait_beats(4.5)  # fin du fondu d'entrée du bleu nuit (60 %)
        act(type="set_master", master="light", value=0.5)
        start = time.perf_counter()
        time.sleep(1.5)
        master_checks.append((start + 0.1, time.perf_counter() - 0.03, 77, (42, 77, 255)))
        act(type="set_master", master="light", value=1.0)
        act(type="set_master", master="video", value=rng.choice([0.3, 1.0]))
        act(type="set_master", master="video", value=1.0)
        act(type="set_quantize", quantize=quantize)
        current = "s1"
        count("masters")
        wait_beats(2)
    else:
        act(type="set_blackout", on=True)
        start = time.perf_counter()
        time.sleep(1.0)
        holds.append(("noir", start, time.perf_counter()))
        act(type="set_blackout", on=False)
        count("noir")
        wait_beats(2)

if recording_since is not None:
    act(type="set_record", on=False)
    st = fresh_state(time.perf_counter())
    recordings.append((recording_since, st[1]))
time.sleep(0.5)
final = last()[2]
send({"cmd": "get_show"})
time.sleep(1.0)
with lock:
    table = [(t, b) for t, b, _ in states]
    all_states = list(states)
act(type="stop")
act(type="return_to_timeline")
stop = True
time.sleep(0.6)

# ── vérifications ──
checks = []


def check(name, ok, detail):
    checks.append(ok)
    log(f"{'OK   ' if ok else 'ÉCHEC'} {name} — {detail}")


# Heures d'envoi plutôt que de réception : le script (Python, Windows) reçoit parfois avec plus
# de 100 ms de retard, ce qui ferait croire qu'une trame calculée avant une division est arrivée
# après. Les retards ne font que s'ajouter : on prend le plus petit. Trames DMX : cadence fixe du
# moteur (44 Hz, aucune perte vérifiée plus bas) ; états : heure du moteur (`uptime`).
PERIOD = 1 / 44.0
gaps = [b[0] - a[0] for a, b in zip(frames, frames[1:])]  # à la réception
if frames:
    off_f = min(t - i * PERIOD for i, (t, *_) in enumerate(frames))
    frames = [(i * PERIOD + off_f, d, r, g, b) for i, (_, d, r, g, b) in enumerate(frames)]
off_s = min(t - st["uptime"] for t, _, st in all_states)
table = [(st["uptime"] + off_s, b) for _, b, st in all_states]
if len(sys.argv) > 3:
    # données brutes, pour une nouvelle analyse
    with open(sys.argv[3], "w", encoding="utf-8") as raw:
        json.dump({"frames": frames, "table": table, "launches": launches, "holds": holds, "masters": master_checks}, raw)
samples = [(t, beat_at(t, table), d, r, g, b) for (t, d, r, g, b) in frames if t >= table[0][0]]

# lancements de scènes : départ sur la division, bon état, au plus une trame après
QBEATS = {"none": 0, "beat": 1, "bar": 4, "four_bars": 16}
on_grid, right_look, late, worst = 0, 0, 0, 0.0
bad = []
checked = 0
for scene, at, q, by_osc, same in launches:
    if QBEATS[q] and abs(at / QBEATS[q] - round(at / QBEATS[q])) < 1e-6:
        on_grid += 1
    elif not QBEATS[q]:
        on_grid += 1
    name, ok = EXPECT[scene]
    win = WINDOW.get(scene, 0.9)
    after = [s for s in samples if at + 0.02 <= s[1] < at + win]
    if not after:
        bad.append(f"{scene}@{at:.1f} : aucune trame")
        continue
    checked += 1
    if all(ok(*s[2:]) for s in after):
        right_look += 1
    else:
        x = next(s for s in after if not ok(*s[2:]))
        bad.append(f"{scene}@{at:.1f} ({name}) : trame {x[2:]} au temps {x[1]:.3f}")
    # retard : première trame conforme après l'heure de la division
    t_boundary = time_at(at, table)
    first = next((s for s in samples if s[0] >= t_boundary - 0.002 and ok(*s[2:])), None)
    if first:
        delay = first[0] - t_boundary
        worst = max(worst, delay)
        if delay > 0.040 and not same:
            late += 1
check("Tous les lancements reçus par le moteur", not lost_launches, f"{len(launches)} reçus, {len(lost_launches)} perdu(s) {lost_launches[:3]}")
check("Lancements sur la division de la quantification", on_grid == len(launches), f"{on_grid}/{len(launches)} (dont {sum(1 for l in launches if l[3])} par OSC)")
check("État lumière juste après chaque lancement", right_look == checked and checked > 0, f"{right_look}/{checked} conformes" + (f" ; {bad[:3]}" if bad else ""))
check("Bascule au plus une trame DMX après la division", late == 0, f"pire écart {worst * 1000:.0f} ms, {late} lancement(s) en retard")

# masters, strobe, flash, noir
fails = []
for what, a, b in holds:
    inside = [s for s in samples if a + 0.08 <= s[0] <= b - 0.03]
    if not inside:
        fails.append(f"{what} : aucune trame")
    elif what == "flash" and not all(s[2:] == (255, 255, 255, 255) for s in inside):
        fails.append(f"flash : {next(s[2:] for s in inside if s[2:] != (255, 255, 255, 255))}")
    elif what == "strobe":
        flips = sum(1 for x, y in zip(inside, inside[1:]) if (x[2] > 128) != (y[2] > 128))
        if flips < 4 or not all(s[3:] == (255, 255, 255) for s in inside):
            fails.append(f"strobe : {flips} bascules")
    elif what == "noir" and not all(s[2] == 0 for s in inside):
        fails.append("noir : gradateur allumé")
for a, b, level, rgb in master_checks:
    inside = [s for s in samples if a <= s[0] <= b]
    if not inside or not all(abs(s[2] - level) <= 2 and s[3:] == rgb for s in inside):
        fails.append(f"master lumière : {inside[0][2:] if inside else 'aucune trame'}")
check("Masters, strobe, flash et noir sur le DMX", not fails, f"{len(holds) + len(master_checks)} essais" + (f" ; {fails[:3]}" if fails else ""))

# enregistrements dans la timeline
show = shows[-1] if shows else None
rec_ok = []
for a, b in recordings:
    blocks = [c for t in (show or {}).get("tracks", []) for c in t["clips"] if c["id"].startswith("r") and c["start"] >= a - 1e-6 and c["start"] + c["length"] <= b + 1.0 + 1e-6]
    rec_ok.append(len(blocks))
check("Passages enregistrés dans la timeline", len(recordings) >= 1 and all(n > 0 for n in rec_ok), f"{len(recordings)} passage(s), blocs posés : {rec_ok}")

# santé du moteur
backwards = sum(1 for (_, x, _), (_, y, _) in zip(all_states, all_states[1:]) if y < x - 1e-9)
check("Horloge qui ne recule jamais", backwards == 0, f"{len(all_states)} états, {backwards} recul(s)")
d, v = final.get("dmx", {}), final.get("video", {})
check("DMX régulier", d.get("late_ticks", 99) <= 2 and d.get("send_errors", 1) == 0, f"{d.get('rate', 0):.1f} Hz, {d.get('packets')} trames, {d.get('late_ticks')} en retard (max {d.get('max_late_ms', 0):.1f} ms), {d.get('send_errors')} erreur(s)")
check("Vidéo sans image en retard", bool(v.get("running")) and v.get("late_frames", 1) == 0 and not v.get("hidden"), f"{v.get('fps', 0):.0f} i/s, {v.get('frames')} images, {v.get('late_frames')} en retard")
# trames perdues : numéro de séquence qui saute (l'heure d'arrivée dépend aussi du script,
# retardé par Windows ou Python ; la régularité d'envoi est vérifiée côté moteur, « DMX régulier »)
lost = sum(((b - a - 1) % 255) for a, b in zip(sequences, sequences[1:]) if b != (a % 255) + 1)
check("Aucune trame Art-Net perdue", bool(sequences) and lost == 0, f"{len(sequences)} trames reçues, {lost} perdue(s) ; plus long écart à la réception {max(gaps) * 1000:.0f} ms" if gaps else "aucune trame")
if len(mem) >= 4:
    half = [m for t, m in mem if t >= mem[len(mem) // 2][0]]
    growth = max(half) - min(half)
    check("Mémoire stable (seconde moitié)", growth < 40, f"{mem[0][1]:.0f} → {mem[-1][1]:.0f} Mo, variation {growth:.0f} Mo sur la seconde moitié")

log("Actions jouées : " + ", ".join(f"{k} {n}" for k, n in sorted(counts.items())))
log(f"\nRÉSULTAT : {'VALIDÉ' if all(checks) else 'À EXAMINER'} ({sum(1 for c in checks if c)}/{len(checks)})")
