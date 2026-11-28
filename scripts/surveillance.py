"""Surveillance d'un test d'endurance du moteur ARKLIGHT LIVE.

Reste connecté au moteur comme l'interface, écoute l'Art-Net envoyé sur 127.0.0.1, et note toute
anomalie : état qui n'arrive plus, horloge qui recule ou dérive, trous dans le DMX, chute de la
cadence vidéo. Bilan chaque minute et à la fin.

    python scripts/surveillance.py 3600 journal.txt
"""
import json, socket, subprocess, sys, threading, time

DURATION = float(sys.argv[1]) if len(sys.argv) > 1 else 3600
LOG = open(sys.argv[2], "a", encoding="utf-8") if len(sys.argv) > 2 else sys.stdout
start = time.time()
anomalies = []

def log(msg):
    LOG.write(f"[{(time.time() - start) / 60:6.2f} min] {msg}\n"); LOG.flush()

def anomaly(msg):
    anomalies.append(msg); log("ANOMALIE " + msg)

# ── Art-Net reçu ─────────────────────────────────────────────
art = {"n": 0, "max_gap": 0.0, "gaps": 0}
def artnet():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", 6454)); s.settimeout(1.0)
    last = None
    while time.time() - start < DURATION + 5:
        try:
            d, _ = s.recvfrom(1024)
        except socket.timeout:
            continue
        if d[:8] != b"Art-Net\0":
            continue
        now = time.perf_counter()
        if last is not None:
            gap = now - last
            art["max_gap"] = max(art["max_gap"], gap)
            if gap > 0.06:  # plus de 2,5 trames manquées
                art["gaps"] += 1
                anomaly(f"trou Art-Net de {gap * 1000:.0f} ms")
        last = now; art["n"] += 1
threading.Thread(target=artnet, daemon=True).start()

# ── Mémoire du moteur (Windows) ─────────────────────────────
def engine_memory_mb():
    """Mémoire privée du moteur en Mo, ou None."""
    try:
        out = subprocess.run(["powershell", "-NoProfile", "-Command",
                              "(Get-Process arklight-live-engine -ErrorAction Stop | Select-Object -First 1).PrivateMemorySize64"],
                             capture_output=True, text=True, timeout=15).stdout.strip()
        return int(out) / 1048576
    except Exception:
        return None

mem = {"first": None, "last": None, "max": 0.0, "now": None}

def memory_sampler():
    """Relevé de mémoire dans son propre fil : PowerShell met ~0,5 s à répondre, ce qui ne doit
    pas retarder la lecture des états (sinon fausses alertes de dérive)."""
    while time.time() - start < DURATION + 5:
        mem["now"] = engine_memory_mb()
        time.sleep(30)
threading.Thread(target=memory_sampler, daemon=True).start()

# ── État du moteur ───────────────────────────────────────────
sock = None
for _ in range(50):
    try:
        sock = socket.create_connection(("127.0.0.1", 47810), timeout=1); break
    except OSError:
        time.sleep(0.2)
if sock is None:
    anomaly("moteur injoignable"); sys.exit(1)
sock.sendall(b'{"cmd":"hello","client":"surveillance","version":"0","protocol":3}\n')
buf = b""; last_msg = time.perf_counter(); prev = None; ref = None; minute = start + 60
states = 0; max_state_gap = 0.0; max_drift_ms = 0.0
# contenu réellement joué, minute par minute : le PAR flashe, la vidéo avance
level_max = 0.0; frames_at_minute = None
while time.time() - start < DURATION + 3:
    try:
        chunk = sock.recv(65536)
    except socket.timeout:
        continue
    except OSError as e:
        log(f"connexion fermée : {e}"); break
    if chunk == b"":
        if time.time() - start < DURATION - 2:
            anomaly("le moteur a coupé la connexion avant la fin")
        else:
            log("moteur arrêté (fin du test)")
        break
    buf += chunk
    *lines, buf = buf.split(b"\n")
    for line in lines:
        if not line.strip():
            continue
        m = json.loads(line)
        if m["msg"] != "state":
            continue
        now = time.perf_counter(); states += 1
        gap = now - last_msg; last_msg = now
        max_state_gap = max(max_state_gap, gap)
        if prev and gap > 0.5:  # le démarrage du moteur (avant le premier état) ne compte pas
            anomaly(f"aucun état pendant {gap * 1000:.0f} ms")
        if prev and m["playing"] and m["beats"] < prev["beats"]:
            anomaly(f"horloge qui recule : {prev['beats']:.3f} → {m['beats']:.3f}")
        if m["playing"]:
            # dérive : temps de l'horloge maître comparé au temps réel, au tempo annoncé
            if ref is None or m["bpm"] != ref[2]:
                ref = (now, m["beats"], m["bpm"])
            expected = ref[1] + (now - ref[0]) * ref[2] / 60
            drift = abs(m["beats"] - expected) * 60 / ref[2] * 1000
            max_drift_ms = max(max_drift_ms, drift)
            if drift > 20:
                anomaly(f"dérive d'horloge de {drift:.0f} ms"); ref = (now, m["beats"], m["bpm"])
        if prev:
            if m["dmx"]["late_ticks"] > prev["dmx"]["late_ticks"]:
                anomaly(f"trame DMX en retard (total {m['dmx']['late_ticks']})")
            if m["dmx"]["send_errors"] > prev["dmx"]["send_errors"]:
                anomaly(f"erreur d'envoi DMX : {m['dmx']['last_error']}")
            if m["video"]["late_frames"] > prev["video"]["late_frames"]:
                anomaly(f"image vidéo pas prête (total {m['video']['late_frames']})")
        level_max = max(level_max, m["dmx"].get("level", 0.0))
        prev = m
    if time.time() >= minute and prev:
        minute += 60
        v, d = prev["video"], prev["dmx"]
        log(f"{prev['bar']:03}.{prev['beat']}.{prev['step']} · DMX {d['rate']:.1f} Hz, {d['packets']} trames, retard max {d['max_late_ms']:.1f} ms"
            f" · Art-Net reçu {art['n']}, écart max {art['max_gap'] * 1000:.0f} ms · vidéo {v['fps']:.0f} i/s, {v['frames']} images"
            f" · dérive max {max_drift_ms:.2f} ms · {len(anomalies)} anomalies")
        m_mb = mem["now"]
        if m_mb is not None:
            # référence prise à la 3e minute (après le chargement et le préchargement)
            if mem["first"] is None and time.time() - start >= 170:
                mem["first"] = m_mb
            mem["last"] = m_mb; mem["max"] = max(mem["max"], m_mb)
            log(f"mémoire privée {m_mb:.1f} Mo")
            if mem["first"] is not None and m_mb - mem["first"] > 100:
                anomaly(f"mémoire en hausse : {mem['first']:.0f} → {m_mb:.0f} Mo")
                mem["first"] = m_mb
        if v["running"] and v.get("hidden"):
            anomaly("sortie vidéo masquée ou réduite : rien n'est affiché")
        if prev["playing"] and level_max < 0.5:
            anomaly(f"le PAR ne flashe plus (niveau max {level_max:.2f} sur la minute)")
        if frames_at_minute is not None and v["running"] and v["frames"] <= frames_at_minute:
            anomaly("plus aucune image vidéo présentée depuis une minute")
        if v["running"] and v.get("layers", 1) == 0:
            anomaly("aucun clip affiché (sortie noire)")
        level_max = 0.0; frames_at_minute = v["frames"]
        if d["rate"] < 40:
            anomaly(f"cadence DMX basse : {d['rate']:.1f} Hz")
        if v["running"] and v["fps"] < 30:
            anomaly(f"cadence vidéo basse : {v['fps']:.0f} i/s")

log("── BILAN DE SURVEILLANCE ──")
log(f"états reçus {states}, plus long silence {max_state_gap * 1000:.0f} ms ; Art-Net reçu {art['n']} trames, plus long écart {art['max_gap'] * 1000:.0f} ms ;"
    f" dérive d'horloge max {max_drift_ms:.2f} ms")
if mem["last"] is not None:
    log(f"mémoire privée : {mem['first'] or 0:.1f} Mo à 3 min → {mem['last']:.1f} Mo à la fin (max {mem['max']:.1f} Mo)")
log(f"{len(anomalies)} anomalies" + ("" if not anomalies else " : " + " | ".join(anomalies[:20])))
log("RÉSULTAT : " + ("RÉUSSI" if not anomalies else "À EXAMINER"))
