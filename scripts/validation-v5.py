"""Validation de la V5 (ouverture) : un show à deux logiciels synchronisés.

Deux moteurs ARKLIGHT tournent sur l'ordinateur, liés comme le seraient ARKLIGHT et le logiciel
lumière d'un autre (sur la boucle locale : pas d'alerte du pare-feu) :

- A : shows/demo-ouverture-a.json (124 BPM), commandes 47810, OSC reçu 127.0.0.1:9000, sortie
  OSC vers B, Art-Net envoyé vers 127.0.0.2 (écouté par ce script), entrée Art-Net univers 5 ;
- B : shows/demo-ouverture-b.json (100 BPM), commandes 47820, OSC reçu 127.0.0.1:9001, Art-Net
  univers 5 envoyé vers A ;
- les deux en Ableton Link sur 127.0.0.1.

Vérifié : tempo et phase communs (Link), changement de tempo de B suivi par A, scène lancée sur A
lancée aussi sur B (OSC), temps et mesures envoyés en OSC, univers 5 de B fusionné dans la sortie
de A (Art-Net), sans boucle de messages.

    python scripts/validation-v5.py rapport.txt
"""
import json
import os
import socket
import subprocess
import sys
import threading
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = open(sys.argv[1], "w", encoding="utf-8") if len(sys.argv) > 1 else sys.stdout
ENGINE = os.path.join(ROOT, "target", "release", "arklight-live-engine.exe")
checks = []


def log(msg):
    OUT.write(msg + "\n")
    OUT.flush()
    if OUT is not sys.stdout:
        print(msg, flush=True)


def check(name, ok, detail):
    checks.append(bool(ok))
    log(f"{'OK   ' if ok else 'ÉCHEC'} {name} — {detail}")


class Engine:
    def __init__(self, show, port, extra):
        # journal du moteur (ARKLIGHT_JOURNAUX : dossier), sinon ignoré
        logdir = os.environ.get("ARKLIGHT_JOURNAUX")
        out = open(os.path.join(logdir, f"moteur-{port}.txt"), "w") if logdir else subprocess.DEVNULL
        self.proc = subprocess.Popen([ENGINE, "--show", os.path.join(ROOT, "shows", show), "--port", str(port), "--no-web", "--no-video", "--link", "--link-ip", "127.0.0.1", "--play"] + extra,
                                     stdout=out, stderr=subprocess.STDOUT)
        self.sock = None
        for _ in range(100):
            try:
                self.sock = socket.create_connection(("127.0.0.1", port), timeout=1)
                break
            except OSError:
                time.sleep(0.1)
        self.buf = b""
        self.state = {}
        self.at = 0.0
        self.lock = threading.Lock()
        self.send({"cmd": "hello", "client": "validation-v5", "version": "0", "protocol": 3})
        threading.Thread(target=self.reader, daemon=True).start()

    def send(self, o):
        self.sock.sendall((json.dumps(o) + "\n").encode())

    def act(self, **a):
        self.send({"cmd": "action", "action": a})

    def reader(self):
        self.sock.settimeout(0.5)
        while True:
            try:
                c = self.sock.recv(1 << 20)
            except socket.timeout:
                continue
            except OSError:
                return
            if not c:
                return
            self.buf += c
            *lines, self.buf = self.buf.split(b"\n")
            for line in lines:
                if b'"msg":"state"' in line:
                    with self.lock:
                        self.state = json.loads(line)
                        self.at = time.perf_counter()

    def get(self):
        with self.lock:
            return self.state, self.at

    def quit(self):
        try:
            self.send({"cmd": "quit", "force": True})
        except OSError:
            pass
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.kill()


subprocess.run(["powershell", "-NoProfile", "-Command", "Get-Process arklight-live-engine -ErrorAction SilentlyContinue | Where-Object { $_.Path -like '*ARKLIGHT LIVE?target?*' } | Stop-Process -Force"], capture_output=True)  # moteurs de développement seulement, jamais la version installée
time.sleep(0.5)

# Art-Net envoyé par A (vers 127.0.0.2)
frames = {}
stop = False


def sniff():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.2", 6454))
    s.settimeout(0.5)
    while not stop:
        try:
            d, _ = s.recvfrom(1024)
        except socket.timeout:
            continue
        if d[:8] == b"Art-Net\0":
            frames.setdefault(d[14] | (d[15] << 8), []).append(d[18:18 + 512])


threading.Thread(target=sniff, daemon=True).start()

log("Validation V5 — deux logiciels synchronisés (A : ARKLIGHT, B : logiciel partenaire)")
a = Engine("demo-ouverture-a.json", 47810, ["--osc", "127.0.0.1:9000", "--artnet-in-ip", "127.0.0.1"])
time.sleep(3)  # A fonde la session Link
b = Engine("demo-ouverture-b.json", 47820, ["--osc", "127.0.0.1:9001"])
time.sleep(8)

sa, ta = a.get()
sb, tb = b.get()
check("Link : les deux logiciels se voient", sa.get("link", {}).get("peers", 0) >= 1 and sb.get("link", {}).get("peers", 0) >= 1,
      f"A voit {sa.get('link', {}).get('peers')} participant(s), B {sb.get('link', {}).get('peers')}")
check("Link : même tempo (B a rejoint la session de A)", abs(sa.get("bpm", 0) - sb.get("bpm", 1)) < 0.05 and abs(sa.get("bpm", 0) - 124) < 0.05, f"A {sa.get('bpm', 0):.2f} BPM, B {sb.get('bpm', 0):.2f} BPM")
# phase : position dans la mesure, ramenée au même instant
errs = []
for _ in range(10):
    sa, ta = a.get()
    sb, tb = b.get()
    if sa and sb:
        beat_b = sb["beats"] + (ta - tb) * sb["bpm"] / 60.0
        d = (sa["beats"] - beat_b) % 4.0
        errs.append(min(d, 4.0 - d))
    time.sleep(0.2)
worst = max(errs) if errs else 9
check("Link : même phase (mesures alignées)", worst < 0.06, f"écart max {worst:.3f} temps ({worst * 60 / 124 * 1000:.0f} ms) sur {len(errs)} mesures")

# B change de tempo : A suit
b.act(type="set_bpm", bpm=130)
time.sleep(2.5)
sa, _ = a.get()
sb, _ = b.get()
check("Link : tempo changé chez B, suivi par A", abs(sa.get("bpm", 0) - 130) < 0.05 and abs(sb.get("bpm", 0) - 130) < 0.05, f"A {sa.get('bpm', 0):.2f}, B {sb.get('bpm', 0):.2f}")

# déclenchement croisé : scène lancée sur A, lancée aussi sur B par OSC
a.act(type="set_quantize", quantize="beat")
b.act(type="set_quantize", quantize="beat")
time.sleep(0.5)
a.act(type="launch_scene", scene="s2")
seen = False
end = time.time() + 4
while time.time() < end and not seen:
    sb, _ = b.get()
    for t in sb.get("live", {}).get("tracks", []):
        if t["track"] == "L1" and (t["playing"].get("slot") == "g3" or (t.get("next") or {}).get("slot") == "g3"):
            seen = True
    time.sleep(0.1)
check("OSC : scène lancée sur A, lancée aussi sur B", seen, "B joue la case de la scène « Montée »" if seen else "B n'a pas suivi")
time.sleep(3)
sa, _ = a.get()
sb, _ = b.get()
sent, received = sa.get("network", {}).get("osc_sent", 0), sb.get("remote", {}).get("osc_messages", 0)
check("OSC : temps, mesures et tempo envoyés par A, reçus par B, sans boucle", sent > 20 and received > 20 and received <= sent + 5 and sent < 2000,
      f"A a envoyé {sent} messages, B en a reçu {received}")

# Art-Net : univers 5 de B fusionné dans la sortie de A
time.sleep(1)
stop = True
time.sleep(0.6)
u5 = frames.get(5, [])
lit = sum(1 for d in u5 if d[0] > 0)
check("Art-Net : univers 5 du partenaire dans la sortie de A", len(u5) > 100 and lit > 0.2 * len(u5), f"{len(u5)} trames reçues de A pour l'univers 5, {lit} avec le PAR du partenaire allumé")
check("Art-Net : univers 0 de A toujours envoyé", len(frames.get(0, [])) > 100, f"{len(frames.get(0, []))} trames")
sa, _ = a.get()
check("Entrée Art-Net de A active", sa.get("network", {}).get("artnet_received", 0) > 100, f"{sa.get('network', {}).get('artnet_received')} trames reçues de B")
dmx = sa.get("dmx", {})
check("DMX de A régulier", dmx.get("late_ticks", 1) == 0, f"{dmx.get('rate', 0):.1f} Hz, {dmx.get('late_ticks')} trame(s) en retard (max {dmx.get('max_late_ms', 0):.1f} ms)")

a.quit()
b.quit()
log(f"\nRÉSULTAT : {'VALIDÉ' if all(checks) else 'À EXAMINER'} ({sum(checks)}/{len(checks)})")
