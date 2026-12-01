"""Validation de la V1 : un morceau entier joué depuis la timeline.

Le moteur doit tourner avec le morceau de démo et envoyer l'Art-Net sur 127.0.0.1 :

    arklight-live-engine --show shows/demo-morceau.json --artnet 127.0.0.1 --output window
    python scripts/validation-v1.py essais/validation-v1.txt

Le script joue le morceau du début à la fin, écoute le DMX réellement envoyé (PAR Astera AX9 en
mode DIM RGB à l'adresse 1 : gradateur, rouge, vert, bleu) et vérifie chaque section.
"""
import json, socket, sys, threading, time

OUT = open(sys.argv[1], "w", encoding="utf-8") if len(sys.argv) > 1 else sys.stdout
END_BEAT = 164.0  # le morceau fait 160 temps ; 4 de plus pour vérifier le noir final


def log(msg):
    OUT.write(msg + "\n"); OUT.flush()
    if OUT is not sys.stdout:
        print(msg)


# ── DMX reçu ──
frames = []  # (heure, gradateur, r, g, b)
stop = False


def artnet():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", 6454)); s.settimeout(0.5)
    while not stop:
        try:
            d, _ = s.recvfrom(1024)
        except socket.timeout:
            continue
        if d[:8] == b"Art-Net\0" and d[8:10] == b"\x00\x50" and len(d) >= 22:
            frames.append((time.perf_counter(), d[18], d[19], d[20], d[21]))


threading.Thread(target=artnet, daemon=True).start()

# ── commandes et état ──
sock = socket.create_connection(("127.0.0.1", 47810), timeout=3)
buf = b""
states = []  # (heure, temps, état)


def send(o):
    sock.sendall((json.dumps(o) + "\n").encode())


def read(wait):
    global buf
    end = time.time() + wait
    while time.time() < end:
        sock.settimeout(max(0.01, end - time.time()))
        try:
            c = sock.recv(1 << 20)
        except socket.timeout:
            break
        if not c:
            break
        buf += c
        *lines, buf = buf.split(b"\n")
        for l in lines:
            if l.strip():
                m = json.loads(l)
                if m["msg"] == "state":
                    states.append((time.perf_counter(), m["beats"], m))


send({"cmd": "hello", "client": "validation-v1", "version": "0", "protocol": 3})
send({"cmd": "action", "action": {"type": "set_clock_source", "source": "internal"}})
send({"cmd": "action", "action": {"type": "stop"}})
send({"cmd": "action", "action": {"type": "set_bpm", "bpm": 124}})
read(0.5)
t_start = time.perf_counter()
send({"cmd": "action", "action": {"type": "play"}})
log("Lecture du morceau de démo depuis la timeline (160 temps à 124 BPM)…")
while True:
    read(0.5)
    if states and states[-1][1] >= END_BEAT:
        break
    if time.perf_counter() - t_start > 120:
        log("ÉCHEC : le morceau n'a pas atteint la fin en 2 minutes")
        break
# les trames qui suivent l'arrêt ne sont pas datables (le temps saute de la fin à 0 entre deux
# états : l'interpolation leur donnait un temps au hasard, et une trame noire tombait parfois au
# milieu d'une section contrôlée) ; la noire de fin est contrôlée à part, par l'heure
t_stop = time.perf_counter()
send({"cmd": "action", "action": {"type": "stop"}})
read(0.3)
stop = True
time.sleep(0.6)


# temps (musical) de chaque trame DMX, par interpolation sur les états reçus
def beat_at(t):
    prev = None
    for ts, b, _ in states:
        if ts >= t:
            if prev is None:
                return b
            t0, b0 = prev
            # retour en arrière (arrêt, saut) : pas d'interpolation à travers, on garde le temps
            # d'avant (sinon une trame de la fin prend un temps au hasard entre la fin et 0)
            if b < b0:
                return b0
            return b0 + (b - b0) * (t - t0) / max(ts - t0, 1e-9)
        prev = (ts, b)
    return states[-1][1] if states else 0.0


samples = [(beat_at(t), d, r, g, b) for (t, d, r, g, b) in frames if t_start <= t < t_stop]


def section(a, b):
    return [s for s in samples if a <= s[0] < b]


checks = []


def check(name, ok, detail):
    checks.append(ok)
    log(f"{'OK ' if ok else 'ÉCHEC'}  {name} — {detail}")


# intro : bleu (0.165, 0.302, 1.0), 60 %, fondu d'entrée sur 8 temps
s = section(9, 31)
check("Intro bleue", s and all(140 <= d <= 165 and r <= 50 and 60 <= g <= 95 and bb >= 240 for _, d, r, g, bb in s),
      f"{len(s)} trames, gradateur {min(x[1] for x in s)}–{max(x[1] for x in s)}" if s else "aucune trame")
s = section(0.2, 3.8)
check("Fondu d'entrée de l'intro", s and s[0][1] < s[-1][1] and s[-1][1] < 140, f"gradateur {s[0][1]} → {s[-1][1]}" if s else "aucune trame")
# montée : violet qui pulse à la mesure
s = section(33, 59)
check("Montée violette en pulsation", s and max(x[1] for x in s) >= 240 and min(x[1] for x in s) <= 10 and all(x[2] >= 170 and x[4] >= 240 for x in s),
      f"gradateur {min(x[1] for x in s)}–{max(x[1] for x in s)}" if s else "aucune trame")
# strobe avant le drop
s = section(60.05, 63.95)
flips = sum(1 for a, b in zip(s, s[1:]) if (a[1] > 128) != (b[1] > 128))
check("Strobe avant le drop", flips >= 12, f"{flips} bascules allumé / éteint en 4 temps")
# drop : flashs blancs et rouge du pattern sur les pas 1 et 9
s = section(64, 124)
reds = [x for x in s if x[2] >= 240 and x[3] <= 60 and x[1] >= 240]
whites = [x for x in s if x[2] >= 240 and x[3] >= 240 and x[4] >= 240 and x[1] >= 200]
check("Drop : flashs blancs et rouge du pattern", len(reds) >= 20 and len(whites) >= 20, f"{len(whites)} trames blanches, {len(reds)} rouges")
# outro : ambre 50 %, fondu de sortie sur 8 temps
s = section(129, 151)
check("Outro ambre", s and all(118 <= d <= 135 and r >= 240 and 120 <= g <= 150 and bb <= 10 for _, d, r, g, bb in s), f"{len(s)} trames")
s = section(152.5, 159.8)
check("Fondu de sortie de l'outro", s and s[0][1] > s[-1][1] and s[-1][1] <= 20, f"gradateur {s[0][1]} → {s[-1][1]}" if s else "aucune trame")
s = section(160.5, 163.5)
check("Noir après la fin du morceau", s and all(x[1] == 0 for x in s), f"{len(s)} trames")
# DMX et vidéo pendant tout le morceau
last = states[-1][2] if states else {}
v, d = last.get("video", {}), last.get("dmx", {})
check("DMX régulier", d.get("late_ticks", 1) == 0 and d.get("send_errors", 1) == 0, f"{d.get('rate', 0):.1f} Hz, {d.get('late_ticks')} trame(s) en retard, {d.get('send_errors')} erreur(s)")
check("Vidéo sans image en retard", v.get("running") and v.get("late_frames", 1) == 0 and not v.get("hidden"), f"{v.get('fps', 0):.0f} i/s, {v.get('frames')} images, {v.get('late_frames')} en retard")
gaps = [b - a for (a, *_), (b, *_) in zip(frames, frames[1:])]
check("Pas de trou dans l'Art-Net", gaps and max(gaps) < 0.06, f"plus long écart {max(gaps) * 1000:.0f} ms" if gaps else "aucune trame")

log(f"\nRÉSULTAT : {'VALIDÉ' if all(checks) else 'À EXAMINER'} ({sum(1 for c in checks if c)}/{len(checks)})")
