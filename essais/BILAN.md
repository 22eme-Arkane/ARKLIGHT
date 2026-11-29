# Bilan des essais — 28 et 29/11/2026

## V0 — Socle : validée

Critère : un clip et un PAR synchronisés sur un BPM, 1 h sans décrochage.

| Passage | Version | Résultat |
|---|---|---|
| 1 (`endurance-v0-2026-11-28.txt`) | première | 1 h sans plantage, horloge dérive max 10 ms ; mais 110 trames DMX en retard (jusqu'à 128 ms) pendant des compilations, et sortie vidéo masquée à partir de 17 min. Corrigé : priorités Windows (`engine/src/priority.rs`), détection de sortie masquée. |
| 2 (`…-b.txt`) | priorités | DMX : 1 trame en retard (26 ms) malgré les compilations. Mais PC mis en veille 3 h au milieu, et blocs « sans fin » de la démo limités à 33 min (vidéo noire, PAR éteint ensuite). Corrigé : anti-veille en lecture, blocs vraiment sans fin, surveillance du contenu (PAR qui flashe, clip affiché). |
| 3 (`…-c.txt`) | complète | **Validé** : 60 min, horloge dérive max 2 ms, 158 400 trames DMX à 44 Hz, 0 erreur, 1 trame en retard de 4 ms (26,8 ms), Art-Net écart max 50 ms, vidéo 844 600 images dont 0 en retard, jamais noire ; mémoire stable (478 → 496 Mo, plate de 30 à 60 min). |

## V1 — Timeline : validée

Critère : un morceau entier joué depuis la timeline.
`scripts/validation-v1.py` sur `shows/demo-morceau.json` (40 mesures à 124 BPM) : **11/11**
(intro bleue en fondu, montée en pulsation, strobe, drop avec pattern, outro en fondu, noir final,
DMX sans retard, vidéo sans retard, Art-Net sans trou). Rapport : `validation-v1-2026-11-28.txt`.
Interface vérifiée à l'écran (timeline, séquenceur, médias, réglages).

## V2 — Live : validée

Critère : un set improvisé de 30 min. `scripts/validation-v2.py` improvise comme un opérateur
(tirage reproductible) sur la grille de démo (5 scènes) : lancements de scènes (dont la moitié par
OSC) et de cases, arrêts, retours à la timeline, changements de quantification et de tempo (dont
tap tempo), masters, strobe et flash maintenus, noir, deux passages enregistrés dans la timeline ;
une tablette (page web) reste connectée. Il vérifie le DMX réellement envoyé et l'état du moteur.

| Passage | Résultat |
|---|---|
| a (`validation-v2-2026-11-28-a.txt`) | 8/10 : 2 images vidéo pas prêtes sur 412 299 ; « trou Art-Net » de 152 ms vu par le script. Le moteur n'avait aucune trame en retard : le retard venait de la réception dans le script. Contrôle remplacé par les trames perdues (numéros de séquence). |
| b (`…-b.txt`) | 9/10 : aucune trame Art-Net perdue ; 5 images vidéo pas prêtes, toutes juste avant une mesure où une case vidéo changeait. Première correction : le lecteur garde les images juste derrière la tête de lecture. |
| c (`…-c.txt`, interrompu à 17 min par la fin de session) et diagnostic | 2 images encore. Diagnostic détaillé : la case jouée avait été lancée sans quantification, la bascule tombait à la mesure suivante, et la dernière image avant la bascule ne durait que quelques millisecondes : la prévision du lecteur, par pas de 1/60 s, passait par-dessus. **Corrigé** : chaque piste garde ce qu'elle jouait juste avant une bascule appliquée (`live.rs`), et le lecteur prépare les images juste avant et juste après chaque bascule et chaque bord de clip (`show.rs`, `video_edges`). |
| 29-a, 29-b | Vidéo parfaite (433 048 puis 423 440 images, 0 en retard). 1 puis 2 lancements sur 243 vus « en retard » : le script datait les trames et les états à leur réception (jusqu'à 197 ms de retard). Script corrigé : il attend que le moteur ait pris chaque lancement en compte, et date trames et états à l'heure d'envoi (cadence DMX fixe, horloge du moteur). |
| **29 final** (`validation-v2-2026-11-29.txt`) | **Validé 11/11** : 242 lancements reçus, tous sur la division (134 par OSC), état lumière juste à chaque fois, au plus 31 ms (une trame DMX) après la division ; 103 essais de masters, strobe, flash et noir conformes ; 2 passages enregistrés (12 et 20 blocs) ; horloge sans recul (43 175 états) ; DMX 79 701 trames à 44 Hz, 0 en retard (max 3,9 ms), 0 erreur ; vidéo 416 980 images à 240 i/s, 0 en retard ; 0 trame Art-Net perdue ; mémoire 482 → 503 Mo (+20 Mo sur la seconde moitié, qui contient un enregistrement : à surveiller pendant l'endurance de 8 h). |

Défauts du moteur trouvés et corrigés par ces essais : image d'une case manquante après un
lancement immédiat (préchargement des premières images), show et état live lus séparément (une
image pouvait montrer la timeline), arrêt de piste ou retour à la timeline qui démarraient la
lecture, image manquante juste avant une bascule (ci-dessus).

Autres essais de la V2 : tablette (lancement de scène depuis le navigateur), OSC (scènes, cases,
masters, flash maintenu), enregistrement vers la timeline (10 blocs posés aux bons temps), Ableton
Link entre deux participants ARKLIGHT (en mémoire et sur de vraies sockets).

## V3 — Mapping : validée

`scripts/validation-v3.py` sur `shows/demo-mapping.json` (vidéoprojecteur à surfaces déformées
et masques, mur de télés) : rendu de contrôle de chaque sortie comparé point par point au canvas
(176 + 128 points justes, fond noir, masques), puis 120 s en direct avec une fenêtre par sortie et
la mire de calage : 240 i/s, 0 image en retard, DMX à 44 Hz. **10/10**
(`validation-v3-2026-11-29.txt`).

## V4 — Lumière avancée : validée

`scripts/validation-v4.py` sur `shows/demo-lumiere.json` (lyres, matrice, tubes Titan, PAR, deux
univers) : mire de contrôle dans le canvas (matrice 8×4 et deux tubes Titan justes pixel par
pixel), lyres en chenillard et en cercle, décalées entre elles, deux univers à 44 Hz ; puis une
vraie vidéo : la matrice suit les images du clip, palette extraite, vidéo sans image en retard. **14/14**
(`validation-v4-2026-11-29.txt`).

## V5 — Ouverture : validée

`scripts/validation-v5.py` : deux moteurs sur le même ordinateur (A : `demo-ouverture-a.json`,
B : `demo-ouverture-b.json`), liés par Ableton Link, OSC et Art-Net sur la boucle locale. Link :
les deux se voient, B adopte le tempo de A, phases alignées à 1 ms près, tempo changé chez B suivi
par A ; OSC : scène lancée sur A lancée aussi sur B, temps et mesures reçus sans boucle ; Art-Net :
l'univers 5 de B ressort fusionné dans la sortie de A ; DMX de A à 44 Hz sans retard.
**10/10** deux fois (`validation-v5-2026-11-29.txt`).

Défaut trouvé : le tempo envoyé chaque seconde par OSC par A écrasait chez B le changement de
tempo que Link venait d'apporter (passage à 9/10). **Corrigé** : un tempo reçu par OSC est ignoré
quand l'horloge suit déjà une source (Link avec participants, MIDI clock, audio).

Entrée audio : essais unitaires sur signaux synthétiques (tempos de 96 à 174 BPM retrouvés à
moins de 1 BPM, phase à moins de 25 ms) ; pas d'écoute du micro dans les essais automatiques.

## Build de test 0.6.0 (29/11/2026)

Avant le build, toutes les validations relancées sur la version finale : V1 11/11, V3 10/10,
V4 14/14, V5 10/10 (quatre passages de suite). Deux passages ratés en chemin, non reproduits :
Link à 0 participant au **premier** lancement après une recompilation (piste : le pare-feu de
Windows examine le nouvel exécutable ; déjà vu avant) et une trame DMX en retard sur un passage
de V5 (deux moteurs, un renifleur et le script sur le même portable). Le build
(`scripts/construire-build.ps1`) a été dézippé dans un dossier neuf et lancé par son fichier .bat :
moteur et interface reliés, titre et clip sur la sortie, DMX à 44 Hz.

## Limites connues

- « Générer un média optimisé » (FFmpeg) jamais essayé : FFmpeg absent de ce PC.
- MIDI clock et MIDI learn testés avec des messages simulés, pas avec un vrai appareil.
- Art-Net essayé en local (127.0.0.1), pas encore sur un vrai node ni un vrai projecteur.
- Endurance de 8 h exigée avant un vrai show : pas encore faite.
- Ableton Link : implémentation native jamais essayée avec un vrai logiciel Link (Ableton Live,
  Rekordbox…) ; à faire avant de compter dessus.
- Tablette et OSC essayés sur cet ordinateur seulement (127.0.0.1), pas encore en Wi-Fi.
- Entrée audio jamais essayée sur un vrai set (table de mixage) ; mapping jamais essayé sur un
  vrai vidéoprojecteur ; lyres et matrices jamais branchées.
