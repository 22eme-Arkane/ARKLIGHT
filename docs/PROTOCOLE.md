# Protocole interface ↔ moteur (version 3)

Code de référence : crate `protocol/` (`arklight-live-protocol`), utilisée par les deux programmes.

## Transport

- Socket **TCP locale** : le moteur écoute sur `127.0.0.1:47810` (jamais sur le réseau).
- **Un message JSON par ligne** (UTF-8, terminé par `\n`). Ligne de plus de 8 Mio : ignorée.
- Plusieurs clients à la fois (interface, futur pupitre tablette, outils de test).
- Un client peut se déconnecter ou planter à tout moment : le moteur continue de jouer.
- Message illisible ou commande inconnue : le moteur répond `error` et continue.

L'aperçu vidéo passera plus tard par une **mémoire partagée** (pas dans la V0).

## Interface → moteur (`cmd`)

| Commande | Exemple |
|---|---|
| Présentation | `{"cmd":"hello","client":"arklight-live","version":"0.0.1","protocol":3}` |
| Action | `{"cmd":"action","action":{"type":"play"}}` |
| État immédiat | `{"cmd":"get_state"}` |
| Nouveau show | `{"cmd":"set_show","show":{…}}` (format : `protocol/src/show.rs`) |
| Show en cours | `{"cmd":"get_show"}` |
| MIDI learn | `{"cmd":"midi_learn","action":"tap"}` (le prochain bouton touché déclenchera « tap » ; `null` annule) |
| Oublier un bouton | `{"cmd":"midi_forget","action":"tap"}` |
| Trames DMX (simulateur 3D) | `{"cmd":"watch_dmx","on":true}` : message `dmx` ~30 fois par seconde tant que `on` |
| Notes et CC reçus (contrôleur MIDI du simulateur) | `{"cmd":"watch_midi","on":true}` : message `midi` dès qu'il en arrive, tant que `on` (les entrées MIDI restent ouvertes par le moteur) |
| Média en aperçu (moniteur) | `{"cmd":"set_preview","media":"C:\\…\\clip.mov"}` ; sans `media` : aucun. Ouvert par le fil des commandes, rendu à part, sans toucher à la sortie |
| Lecture propre de l'aperçu | `{"cmd":"preview_play","playing":true}` (lecture), `false` (pause), sans `playing` : calé sur la timeline. Vitesse d'origine du média ; un nouveau `set_preview` revient au calage sur la timeline |
| Scène, case ou pattern en aperçu (14/12) | `{"cmd":"preview_live","scene":"s2"}`, `{"cmd":"preview_live","slot":"c4"}` ou `{"cmd":"preview_live","pattern":"q1"}` : composé dans l'image « média en aperçu » (source 1) à la place du média, sans toucher à la sortie ; tout absent : fin de l'aperçu. Transport arrêté : l'aperçu avance à son propre rythme |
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
| `set_clock_source` | `source` | `internal` (horloge interne, tap), `midi_clock` (suit la MIDI clock reçue), `link` (suit la session Ableton Link) `audio` (suit le tempo détecté sur l'entrée audio, ouverte si besoin) ou `timecode` (suit le MIDI timecode reçu, quarts d'image F1, au tempo du show ; `midi.timecode` dans l'état) |
| `launch_slot` | `slot` | lance une case de la grille live sur sa piste, à la prochaine division de la quantification ; à l'arrêt, la lecture démarre et la case part tout de suite |
| `launch_scene` | `scene` | lance toutes les cases d'une scène ; les pistes sans case dans la scène s'arrêtent ; si la scène a un `pattern`, le séquenceur bascule au même temps (`""` : il s'arrête) |
| `set_sequencer` | `pattern` (identifiant ou `null`), `quantized` (facultatif) | séquenceur par piste : joue ce pattern (`null` : arrêt), tout de suite ou à la prochaine division de la quantification ; chaque ligne allumée (`Pattern::lanes`) met sa piste à 100 % sur un pas allumé et à 0 % sur un pas éteint (opacité vidéo, intensité lumière) ; le pattern tourne depuis le temps 0 |
| `stop_track` | `track` | la piste ne joue plus rien (ni grille, ni timeline), quantifié |
| `stop_all` | | toutes les pistes s'arrêtent, quantifié |
| `return_to_timeline` | `track` (facultatif) | la piste (ou toutes) suit de nouveau la timeline, quantifié |
| `set_quantize` | `quantize` | `none`, `beat`, `bar` ou `four_bars` (rangé dans le show) |
| `set_master` | `master`, `value` | `video` (opacité générale), `light` (intensité générale) ou `crossfade` (crossfader des decks vidéo : 0 = A seul, 0,5 = les deux, 1 = B seul), 0 à 1 |
| `set_autopilot` | `on`, `phrase_bars` (facultatif) | pilote automatique : une scène au début de chaque phrase de `phrase_bars` mesures (8 par défaut) |
| `set_programmer` | `fixtures` (identifiants), `level?` 0..1, `color?` [r,g,b] 0..1, `position?` [pan,tilt] 0..1 | programmeur (ligne de commande lumière) : ces projecteurs prennent ce niveau et / ou cette couleur par-dessus le show, même à l'arrêt ; s'ajoute aux réglages déjà faits ; le noir général l'emporte |
| `clear_programmer` | — | rend tous les projecteurs au show (programmeur et console) |
| `set_console` | `fixtures` (identifiants, même modèle et même mode), `values` (une valeur par canal du mode : 0..65535 pour un canal fin de la bibliothèque, 0..255 sinon) | console canal par canal du simulateur : ces canaux par-dessus le show et le programmeur, même à l'arrêt ; le noir général l'emporte |
| `release_console` | `fixtures?` (vide : tous) | rend ces projecteurs au show |
| `run_macro` | `id` | lance une macro du show : chaque pas (commande du MIDI learn) part après son attente en temps, au tempo du lancement |
| `stop_macros` | — | abandonne les pas de macro encore en attente |
| `set_track_level` | `track`, `value` | niveau d'une piste (console), 0..1 : opacité (vidéo) ou intensité (lumière) ; pas enregistré dans le show ; repris dans `live.tracks[].level` |
| `set_strobe` | `on` | strobe général blanc (4 éclairs par temps) tant que `on` |
| `set_flash` | `on` | plein feu blanc tant que `on` (hors master lumière) |
| `set_test_pattern` | `on` | mire de calage du mapping sur toutes les sorties (grille, bords, couleur par surface) |
| `set_audio_input` | `on`, `device` (facultatif) | entrée audio écoutée (numéro dans `audio.devices` ; absent : celle de Windows, souvent le micro de l'ordinateur) |
| `set_audio_filter` | `on` | filtre anti-bruit et anti-foule de l'analyse audio (activé au démarrage) |
| `set_video_output` | `on` | fenêtres de sortie vidéo ouvertes ou fermées ; fermées, le rendu continue hors écran à 60 i/s (moniteurs, pixel mapping) ; état : `video.output_off`. Démarrer sans fenêtre : `--output off`. OSC : `/arklight/video_output`. Fermer la fenêtre de sortie (hors lecture) revient à `on: false` |
| `set_record` | `on` | enregistre la performance live ; à l'arrêt, chaque passage sur une case devient un bloc de la timeline (la plage jouée est écrasée), chaque arrêt efface la plage |

### Show

`set_show` : le moteur vérifie le show, ouvre les clips et prépare le patch **à côté**, puis
bascule d'un coup entre deux images ; il répond `{"msg":"show_loaded","ok":true,"errors":[]}`.
Show invalide : `ok` à `false`, l'ancien show continue de jouer. Un clip illisible n'empêche pas
le reste de jouer (il est signalé dans `errors` et reste noir).

L'interface demande `get_show` à la connexion : le moteur garde le show, même si l'interface
est fermée et rouverte.

## Moteur → interface (`msg`)

- `hello` à la connexion : `{"msg":"hello","engine":"arklight-live-engine","version":"0.0.1","protocol":3}`.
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
- `dmx` (après `watch_dmx`) : `{"msg":"dmx","universes":[{"universe":0,"data":"ff00…"}]}`, les
  512 octets de chaque univers envoyé, en hexadécimal (après la fusion de l'entrée Art-Net).
- `midi` (après `watch_midi`) : `{"msg":"midi","messages":[{"device":"…","data":[176,7,64]}]}`, les notes et CC
  reçus depuis le message précédent (pas ceux d'un MIDI learn en cours dans le moteur).

## Grille live

Chaque piste (hors audio) suit à tout instant **la timeline**, **une case de la grille** ou
**rien**. Un lancement porte l'instant où il part (en temps) : vidéo, lumière et DMX basculent
au même temps. Priorités : la grille passe par-dessus la timeline (LTP), puis master lumière,
strobe, flash ; le noir général l'emporte sur tout.

L'état porte `live` :

```json
"live":{"quantize":"bar","recording":false,"record_start":0.0,"sequencer":"q1","sequencer_next":null,
        "masters":{"video":1.0,"light":1.0,"strobe":false,"flash":false},
        "tracks":[{"track":"V1","playing":{"type":"slot","slot":"g5"},"next":null,"next_at":0.0},
                  {"track":"L1","playing":{"type":"timeline"},"next":{"type":"slot","slot":"g7"},"next_at":64.0},
                  {"track":"L2","playing":{"type":"stopped"},"next":null,"next_at":0.0}]}
```

`sequencer` : pattern qui joue (`null` : arrêté) ; `sequencer_next` : bascule en attente (`""` : arrêt).
Le pattern joué à l'ouverture du show est `Show::sequencer`.

Les masters, l'état des pistes et l'enregistrement ne sont pas rangés dans le show : ils
reviennent à zéro au redémarrage du moteur.

## Mapping

Le show porte `mapping` (`protocol/src/mapping.rs`, voir `docs/V3_PLAN.md`) :

```json
"mapping":{"canvas":[1920,1080],"outputs":[
  {"id":"projecteur","name":"Vidéoprojecteur","screen":{"type":"auto"},
   "surfaces":[{"id":"face-g","name":"Face gauche","source":[0,0,0.5,1],
                "warp":{"type":"corners","points":[[0.1,0.2],[0.45,0.3],[0.45,0.85],[0.1,0.7]]},
                "opacity":1,"blend":[0,0,0.1,0],"enabled":true}],
   "masks":[{"id":"dj","name":"DJ","points":[[0.42,1],[0.42,0.8],[0.58,0.8],[0.58,1]],"invert":false}]}]}
```

`screen` : `auto` (2e écran, sinon fenêtre), `window`, ou `{"type":"screen","index":2}`. `warp` :
`corners` (4 coins : haut gauche, haut droit, bas droit, bas gauche) ou
`{"type":"grid","cols":3,"rows":3,"points":[…]}`. Un mapping sans sortie montre tout le canvas
sur la sortie choisie au lancement du moteur (`--output`). `--output window` met toutes les
sorties en fenêtres. L'état porte `video.test_pattern`.

## Lumière avancée (V4)

Projecteurs définis dans le show (`fixture_types`, voir `protocol/src/lighting.rs`), patchés comme
`"fixture":"show:spot"`. Patch : `universe`, `position` (plan), `canvas_area` (pixel mapping),
`calibration` (gains R, V, B). Cue : effets `chase`, `wave`, `random` en plus des précédents, et
`fx` :

```json
"fx":{"spread":1.0,"color_from":{"type":"video"},
      "movement":{"type":"circle","center":[0.5,0.4],"size":0.2,"beats":8}}
```

`color_from` : `fixed`, `{"type":"rainbow","beats":8}`, `video`, `{"type":"palette","index":0}`.
`movement` : `none`, `position`, `circle`, `eight`, `sweep`. L'état porte `dmx.universes`,
`dmx.fixtures` (couleur, intensité, pan, tilt de chaque projecteur) et `palette` (5 couleurs de
la vidéo). Option du moteur `--test-card` : mire de contrôle dans le canvas (essais du pixel
mapping).

## Ouverture (V5)

**Entrée audio** (`set_audio_input`, option `--audio`, `--audio-device N`) : le moteur écoute une
entrée de Windows (waveIn, 44,1 kHz mono) et l'analyse dans son propre fil : niveau général,
basses, médiums et aigus (gain automatique), attaques, tempo (autocorrélation des attaques, 70 à
180 BPM) et phase. L'état porte `audio` : `enabled`, `devices`, `device`, `level`, `bass`, `mid`,
`high`, `bpm`, `confidence`, `signal_db` (niveau réel reçu, avant le gain automatique), `filter`,
`crowd` (foule écartée en ce moment), `last_error` (dont « aucun son reçu » après 4 s de silence
pur : micro coupé ou bloqué par Windows).

**Micro de l'ordinateur** : sans carte son, l'entrée par défaut (ou le micro choisi) écoute la
musique jouée sur une enceinte. **Filtre anti-bruit et anti-foule** (`set_audio_filter`, OSC
`/arklight/audio_filter`) : le minimum de chaque bande sur 3 s (fond de la salle) est retiré ; les
cris et les applaudissements (médiums et aigus qui bondissent sans les basses) sont ramenés à la
part habituelle pendant au plus 8 s ; les frappes et le tempo ne suivent que les basses. Horloge `audio` : le tempo suit le tempo détecté (quand
la confiance suffit) et les temps de l'horloge sont recalés sur les temps détectés (au-delà de 3 % de temps d'écart). Cue : `fx.audio`
(`none`, `level`, `bass`, `mid`, `high`) module l'intensité par cette bande.

**Sortie OSC** vers les destinations du show (`"network":{"osc_out":["192.168.1.30:9000"]}`) :
`/arklight/beat` n (chaque temps), `/arklight/bar` n (chaque mesure), `/arklight/bpm` f (à chaque
changement et chaque seconde), `/arklight/scene/N` (chaque scène lancée). Un deuxième ARKLIGHT
qui écoute ces messages lance les mêmes scènes ; un message reçu par OSC n'est jamais renvoyé
(pas de boucle entre deux logiciels qui s'écoutent). Le tempo reçu par OSC est ignoré quand
l'horloge suit déjà une source (Link avec des participants, MIDI clock, audio).

**Entrée Art-Net** (`"network":{"artnet_in":[5]}`, option `--artnet-in-ip IP`) : les univers
listés, envoyés par un autre logiciel lumière, sont fusionnés avec ceux du show (HTP : le plus
fort l'emporte) avant l'envoi ; les trames du moteur lui-même sont ignorées. Une entrée muette
depuis plus de 2 s ne compte plus.

**Entrée sACN** (`"network":{"sacn_in":[1]}`, même option `--artnet-in-ip IP`) : le moteur rejoint
les groupes multicast E1.31 des univers listés (1 à 63999) et les fusionne comme l'Art-Net reçu.

L'état porte `network` : `osc_out`, `osc_sent`, `artnet_in`, `artnet_received`, `sacn_in`,
`sacn_received`, `last_error`.
Options du moteur : `--port N` (socket de commandes, 47810 par défaut ; plusieurs moteurs sur un
même ordinateur), `--link-ip IP` (interface d'Ableton Link).

## Fonctions avancées (V6)

- **Titrage** : un clip vidéo porte un texte au lieu d'un média :
  `{"type":"video","media":"","title":{"text":"ARKLIGHT\nLIVE","size":0.12,"color":[1,1,1],"position":[0.5,0.5],"font":""}}`
  (`size` : hauteur des lettres en part du canvas ; `font` : fichier de `C:\Windows\Fonts` ou
  chemin, vide : Segoe UI gras). Dessiné au chargement du show, à la taille du canvas.
- **Decks** : une piste vidéo peut porter `"deck":"A"` ou `"deck":"B"` ; le master `crossfade`
  dose les deux decks. OSC : `/arklight/crossfade` ou `/arklight/master/crossfade` (0..1).
- **Pilote automatique** : `set_autopilot` ; OSC `/arklight/autopilot` 1 / 0. L'état porte
  `autopilot` : `enabled`, `phrase_bars`, `scene` (dernière lancée), `next_at`, `launches`.
- **Frappes** : `fx.audio` peut valoir `kick` (éclat à chaque frappe de grosse caisse détectée).

## Moniteurs de l'interface

Port local à part : **port des commandes + 3** (47813 par défaut), sur 127.0.0.1 seulement. Tant
qu'un client y est connecté, le moteur relit 25 fois par seconde, sans attendre la carte
graphique, une image réduite de la sortie (canvas, 512 points de large) et le rendu du média en
aperçu (`set_preview`), et l'image de la sortie après mapping (surfaces de la première sortie), et les envoie : `ALMF`, source (u32 : 0 timeline / canvas, 1 média en aperçu, 2 sortie après mapping), largeur,
hauteur (u32), numéro (u64), tous en petit-boutien, puis largeur × hauteur × 4 octets RVBA.
Sans client, rien n'est relu.

## Effets vidéo, lignes vidéo

- Clip vidéo : `"effects":[{"kind":"pixelate","amount":0.6}]` (4 au plus rendus, dans l'ordre) ;
  genres : `invert`, `grayscale`, `sepia`, `hue`, `posterize`, `vignette`, `pixelate`, `blur`,
  `zoom`, `mirror_h`, `mirror_v`, `kaleido`, `rgb_shift`, `strobe` (liste : `VIDEO_EFFECTS`).
  Rendus dans le shader de composition (`engine/src/video/shader.wgsl`).
- Ligne de pattern : `"media":"…"` en fait une ligne vidéo. Un bloc de pattern se pose aussi sur
  une piste vidéo : ses lignes vidéo y allument leur média sur leurs pas (« déclencher » : éclat
  qui décroît pendant le pas ; « maintenir » : plein).

## Keyframes d'un clip

- Tout clip de la timeline (vidéo, titre, cue) : `"anim":[{"param":"opacity","keys":[{"t":0,"v":0},
  {"t":4,"v":1,"curve":"smooth"}]}]` ; `t` en temps depuis le début du clip (pas de 1/96 de temps),
  `curve` vers la clé suivante : `linear` (par défaut, omis), `hold`, `smooth`, `ease_in`, `ease_out`.
  Avant la première clé et après la dernière, la valeur reste celle de la clé du bord.
- Paramètres : vidéo `opacity`, `tx`, `ty`, `scale_x`, `scale_y`, `rotate` (degrés),
  `effect_amount_N` (réglage du N-ième effet) ; cue `intensity`, `red`, `green`, `blue` (la couleur
  animée passe en RVB). Les cases du Live n'ont pas de keyframes.
- Lues par le moteur au rendu sans allocation (`PreparedAnim`, `engine/src/show.rs`) ; modèle et
  interpolation partagés : `protocol/src/anim.rs`.

## Tablette (page web + WebSocket)

Le moteur sert une page web sur `0.0.0.0:47811` (option `--web ADRESSE:PORT`, `--no-web` pour la
couper) : sur une tablette du même réseau, ouvrir l'adresse affichée dans Réglages
(`http://<ordinateur>:47811`). Aucune installation. La page parle le même protocole JSON sur un
WebSocket (`/ws`), **actions seulement** : `action`, `get_show`, `get_state` (une tablette ne
peut ni charger un show ni arrêter le moteur). Le moteur lui envoie l'état ~15 fois par seconde
et le show à chaque nouvelle version. Au plus 16 tablettes à la fois.

Au premier lancement, Windows demande d'autoriser le moteur sur le réseau privé : accepter, sinon
la tablette ne le voit pas.

## OSC

Le moteur écoute l'OSC en UDP sur `0.0.0.0:8000` (option `--osc ADRESSE:PORT`, `--no-osc`), pour
TouchOSC, Open Stage Control ou le logiciel d'un autre. Un bouton envoie 1 à l'appui et 0 au
relâché : seul l'appui déclenche (strobe et flash suivent le bouton).

| Adresse | Argument | Action |
|---|---|---|
| `/arklight/play`, `/pause`, `/toggle_play`, `/stop`, `/tap` | | transport |
| `/arklight/bpm` | tempo | tempo |
| `/arklight/nudge` | delta | tempo ± delta |
| `/arklight/blackout` | 1 / 0 (rien : bascule) | noir général |
| `/arklight/scene/N` | | lance la scène N (1 = la première) |
| `/arklight/slot/PISTE/N` | | lance la case de la piste PISTE dans la scène N |
| `/arklight/stop_track/PISTE`, `/arklight/stop_all` | | arrêts |
| `/arklight/timeline`, `/arklight/timeline/PISTE` | | retour à la timeline |
| `/arklight/quantize/none`, `…/beat`, `…/bar`, `…/four_bars` | | quantification |
| `/arklight/master/video`, `/arklight/master/light` | 0..1 | masters |
| `/arklight/strobe`, `/arklight/flash` | 1 / 0 | maintenus |
| `/arklight/record` | 1 / 0 | enregistrement vers la timeline |

L'état porte `remote` : `web_urls`, `web_clients`, `osc`, `osc_messages`, `last_error`.

## Ableton Link

`set_clock_source` avec `link` (bouton INT → MIDI → LINK de la barre du haut, ou option
`--link` du moteur) : le moteur rejoint la session Link du réseau local (Ableton Live,
Rekordbox, Traktor, Serato…). Le tempo suit la session et la phase est alignée sur la mesure
(quantum de 4 temps) ; un tap ou un tempo tapé est proposé à toute la session. Sans autre
participant, le moteur fonde sa propre session.

Implémentation native du protocole (`engine/src/link.rs`), sans la bibliothèque d'Ableton
(GPLv2). Vérifiée entre deux participants ARKLIGHT (en mémoire et sur de vraies sockets), **pas
encore avec un vrai logiciel Link** : à essayer avec Ableton Live ou Rekordbox avant un show.
Au premier usage, Windows demande d'autoriser le moteur sur le réseau privé.

L'état porte `link` : `enabled`, `peers` (autres participants de la session), `bpm`, `synced`,
`last_error`.

## Démarrage

L'interface se connecte au moteur ; si aucun moteur ne répond, elle lance `arklight-live-engine`
(placé à côté d'elle) puis réessaie toutes les secondes. Fermer l'interface n'arrête pas le moteur.

## MIDI

Le MIDI arrive directement au moteur (pas à l'interface) : il fonctionne interface fermée.
Commandes apprises (`midi_learn`, `ControlAction` de `protocol/src/show.rs`) :
- boutons : `toggle_play`, `stop`, `tap`, `blackout`, `bpm_up`, `bpm_down`, `next_marker`,
  `prev_marker`, `stop_all`, `all_to_timeline`, `record`, `flash` et `strobe` (tant que le bouton
  est tenu), et celles qui visent un élément : `{"launch_scene":{"scene":"s1"}}`,
  `{"launch_slot":{"slot":"k1"}}`, `{"stop_track":{"track":"V1"}}`, `{"track_timeline":{"track":"V1"}}` ;
- faders (CC 0..127) : `master_video`, `master_light`, `crossfade`, `bpm` (60 à 187 BPM),
  `{"track_level":{"track":"V1"}}`.

Un bouton n'agit qu'au front (note jouée, CC qui passe la moitié) ; un fader suit la valeur du CC.
Pendant l'apprentissage, une note jouée ou n'importe quel mouvement de CC est retenu. Les
correspondances sont rangées dans le show (`midi_map`) ; les shows d'avant (commandes simples)
se relisent tels quels. L'état porte `midi.devices`, `midi.clock_present`, `midi.clock_bpm` et
`midi.learning` (commande en attente).
