# Protocole interface ↔ moteur (version 2)

Code de référence : crate `protocol/` (`arklight-live-protocol`), utilisée par les deux programmes.

## Transport

- Socket **TCP locale** : le moteur écoute sur `127.0.0.1:47810` (jamais sur le réseau).
- **Un message JSON par ligne** (UTF-8, terminé par `\n`). Ligne de plus de 64 Kio : ignorée.
- Plusieurs clients à la fois (interface, futur pupitre tablette, outils de test).
- Un client peut se déconnecter ou planter à tout moment : le moteur continue de jouer.
- Message illisible ou commande inconnue : le moteur répond `error` et continue.

L'aperçu vidéo passera plus tard par une **mémoire partagée** (pas dans la V0).

## Interface → moteur (`cmd`)

| Commande | Exemple |
|---|---|
| Présentation | `{"cmd":"hello","client":"arklight-live","version":"0.0.1","protocol":1}` |
| Action | `{"cmd":"action","action":{"type":"play"}}` |
| État immédiat | `{"cmd":"get_state"}` |
| Nouveau show | `{"cmd":"set_show","show":{…}}` (format : `protocol/src/show.rs`) |
| Show en cours | `{"cmd":"get_show"}` |
| MIDI learn | `{"cmd":"midi_learn","action":"tap"}` (le prochain bouton touché déclenchera « tap » ; `null` annule) |
| Oublier un bouton | `{"cmd":"midi_forget","action":"tap"}` |
| Arrêt du moteur | `{"cmd":"quit"}` (refusé pendant la lecture) ou `{"cmd":"quit","force":true}` |

### Actions (`action.type`)

Toute commande (souris, clavier, MIDI, OSC, tablette) devient une de ces actions.

| Action | Champs | Effet |
|---|---|---|
| `play` | | lecture depuis la position actuelle |
| `pause` | | arrêt sur place ; la lumière reste figée |
| `toggle_play` | | lecture ↔ pause |
| `stop` | | arrêt et retour à 001.1.1 |
| `set_bpm` | `bpm` | tempo, ramené entre 20 et 300 ; sans saut de position |
| `nudge_bpm` | `delta` | ajoute `delta` au tempo |
| `tap` | | tap tempo (moyenne des derniers appuis, remise à zéro après 2 s) |
| `set_blackout` | `on` | noir général lumière |
| `seek` | `beat` | place la tête de lecture (en temps depuis le début) |
| `set_clock_source` | `source` | `internal` (horloge interne, tap) ou `midi_clock` (suit la MIDI clock reçue) |

### Show

`set_show` : le moteur vérifie le show, ouvre les clips et prépare le patch **à côté**, puis
bascule d'un coup entre deux images ; il répond `{"msg":"show_loaded","ok":true,"errors":[]}`.
Show invalide : `ok` à `false`, l'ancien show continue de jouer. Un clip illisible n'empêche pas
le reste de jouer (il est signalé dans `errors` et reste noir).

L'interface demande `get_show` à la connexion : le moteur garde le show, même si l'interface
est fermée et rouverte.

## Moteur → interface (`msg`)

- `hello` à la connexion : `{"msg":"hello","engine":"arklight-live-engine","version":"0.0.1","protocol":2}`.
  Si `protocol` diffère, l'interface prévient l'utilisateur.
- `state` environ **30 fois par seconde** (et après `get_state`) :

```json
{"msg":"state","playing":true,"bpm":124.0,"beats":37.52,"bar":10,"beat":2,"step":3,
 "blackout":false,"uptime":312.4,
 "dmx":{"target":"255.255.255.255:6454","universe":0,"fixture":"Astera AX9 PowerPAR · DIM RGB · adr. 1",
        "rate":44.0,"packets":13744,"send_errors":0,"late_ticks":0,"max_late_ms":1.2,"level":0.41,"last_error":""},
 "video":{"running":true,"output":"Écran 2 · 1920×1080","gpu":"NVIDIA …","clip":"test.mov",
          "clip_info":"Hap1 640×360 · 30 i/s · 60 images","fps":60.0,"frames":18744,"late_frames":0,"last_error":""}}
```

- `show` : `{"msg":"show","show":{…}}` (réponse à `get_show`).
- `show_loaded` : voir plus haut. L'état porte aussi `show_name` et `show_rev` (compteur qui
  change à chaque show chargé : l'interface redemande alors le show).
- `error` : `{"msg":"error","message":"…"}`.

## Démarrage

L'interface se connecte au moteur ; si aucun moteur ne répond, elle lance `arklight-live-engine`
(placé à côté d'elle) puis réessaie toutes les secondes. Fermer l'interface n'arrête pas le moteur.

## MIDI

Le MIDI arrive directement au moteur (pas à l'interface) : il fonctionne interface fermée.
Actions pilotables par un bouton (`midi_learn`) : `toggle_play`, `stop`, `tap`, `blackout`,
`bpm_up`, `bpm_down`, `next_marker`, `prev_marker`. Les boutons appris sont rangés dans le show
(`midi_map`). L'état porte `midi.devices`, `midi.clock_present`, `midi.clock_bpm` et
`midi.learning` (action en attente d'un bouton).
