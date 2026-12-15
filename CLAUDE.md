# CLAUDE.md — ARKLIGHT LIVE

Instructions pour Claude Code sur ce projet. Le cahier des charges complet (document vivant) :
https://claude.ai/artifact/Nqn1m9CEe8Mc95SCJfmxwq — en cas de doute, il fait foi.

## Le projet en bref

Logiciel Windows de live vidéo + lumière sur timeline musicale (façon DaVinci Resolve), avec
séquenceur à pas (16/32/64), grille live (façon Resolume), lumière DMX (façon Blackout), mapping de
projection, pixel mapping et simulateur 3D. Utilisé en show : **il ne doit jamais planter en live**.
La stabilité passe avant toute fonctionnalité.

Langue : identifiants de code en anglais ; commentaires, docs et textes d'interface en français
(traduits en anglais via `@tr`), comme dans ARKLIGHT.

## Fusion avec ARKLIGHT (décidée le 28/11/2026)

ARKLIGHT LIVE va absorber ARKLIGHT : tous ses projecteurs (y compris cinéma) et toutes ses
fonctions y seront intégrés, et le programme gardera à terme le seul nom **ARKLIGHT**.
En attendant : réutiliser les crates d'ARKLIGHT comme dépendances (jamais de copie), et ne pas
figer le nom « ARKLIGHT LIVE » là où il serait pénible à changer (dossier des réglages : une
seule constante, `ui/src/settings.rs`). Le plan d'intégration et le renommage restent à faire.

## Architecture (décidée)

Workspace Rust unique, deux programmes séparés :

- `engine/` (`arklight-live-engine`) — joue le show : horloge maître, rendu vidéo (wgpu), mapping,
  sorties vidéo, DMX (Art-Net/sACN), entrées MIDI/OSC/tablette, Ableton Link. Continue à jouer
  même si l'interface est fermée ou plantée. Sert aussi la page tablette (`engine/web/`).
- `ui/` (`arklight-live`, Slint) — édite et pilote le show. Ne fait jamais de temps réel critique.
  Fichiers `.slint` dans `ui/slint/`, traductions dans `ui/translations/`.
- `protocol/` (`arklight-live-protocol`) — messages échangés et format du show, partagés par les deux programmes.
- `media-probe/` (`arklight-live-media`) — lecture des en-têtes de médias (QuickTime, HAP), partagée.
- `common/` (`arkane-common`) — mécaniques communes reprises d'ARKLIGHT (mise à jour automatique).
- Lien UI ↔ moteur : socket locale pour les commandes et l'état (`docs/PROTOCOLE.md`) ;
  mémoire partagée pour l'aperçu vidéo (à venir).
- Toute commande (souris, MIDI, OSC, tablette, clavier) devient une **action** du moteur.
  Aucun contrôleur n'est codé en dur.
- Une seule **horloge maître**, dans le moteur.
- Fichier show : format texte lisible et versionnable (JSON via serde).

## Réutiliser ARKLIGHT — ne pas recoder ce qui existe

ARKLIGHT (`..\ARKLIGHT PC\rust`, même auteur, Apache-2.0, Rust + Slint + wgpu) contient déjà
beaucoup de briques. Avant d'écrire une fonction, vérifier si elle existe là-bas.
Les crates sont déclarées dans `[workspace.dependencies]` du `Cargo.toml` racine (chemin relatif).

| Besoin | Où le prendre dans ARKLIGHT |
|---|---|
| Simulateur 3D (scène, projecteurs, faisceaux, ombres) | `arklight-render` |
| Bibliothèque de projecteurs, moteur lumière, DMX, annuler/rétablir | `arklight-core` |
| Art-Net, sACN, RDM | `arklight-net` |
| Contrôleurs MIDI | `arklight-midi` |
| Fournisseurs d'IA, AIODOS, Ollama, clés | `arklight-ai` |
| Plan de feu, exports | `arklight-plot` |
| Mise à jour automatique (Releases GitHub) | `arklight-desktop/src/update.rs` |
| Traduction FR/EN (`@tr`, .po, `i18n.rs`) | `arklight-desktop/build.rs`, `src/i18n.rs`, `ui/translations/` |
| Raccourcis personnalisables, clavier AZERTY dessiné | `arklight-desktop/src/shortcuts.rs` |
| Instance unique, nouveautés, projets, dictée / commande vocale | `arklight-desktop/src/single.rs`, `news.rs`, `projects.rs`, `dictation.rs`, `voice.rs` |
| Composants d'interface, icônes, dialogues | `arklight-desktop/ui/*.slint`, `ui/icons/` |

Le code d'`arklight-desktop` est une application, pas une bibliothèque : pour le réutiliser,
extraire les mécaniques communes (mise à jour, i18n, raccourcis, instance unique…) dans une crate
partagée (ex. `arkane-common`) utilisée par les deux logiciels, plutôt que de copier-coller.
**Ne jamais modifier ARKLIGHT sans le demander à Matthieu.**

## Règles de stabilité (obligatoires dans `engine/`)

- Pas de `unwrap()` / `expect()` / `panic!` dans les chemins exécutés pendant le show.
- Pas de chargement de fichier, de décodage lourd ni d'allocation importante dans la boucle de
  rendu ou DMX : tout est préparé à l'avance.
- Repli : clip illisible → dernière image conservée ; commande manquante → DMX figé sur son dernier état.
- Fils d'exécution séparés : horloge, rendu, DMX (~44 Hz), entrées.
- Pas de mise à jour, de génération IA ni de tâche lourde en mode show.
- Chaque version se valide par un test d'endurance (1 h pour la V0, 8 h avant un vrai show).

## Vocabulaire (à utiliser dans le code)

| Français | Code |
|---|---|
| Show | `Show` |
| Piste | `Track` |
| Clip vidéo | `VideoClip` |
| Cue lumière | `LightCue` |
| Pattern / pas | `Pattern` / `Step` |
| Scène | `Scene` |
| Fixture | `Fixture` |
| Surface | `Surface` |
| Action | `Action` |
| Média optimisé / proxy | `OptimizedMedia` / `ProxyMedia` |

## Interface

- Deux apparences dès le départ : **Resolve** (sombre, par défaut) et **Studio clair**, au choix.
  Détails : `docs/THEME.md` et `ui/slint/theme.slint` (global `Theme`, propriété `light`).
  Ne jamais coder une couleur en dur : toujours passer par `Theme`.
- Maquettes : https://claude.ai/artifact/Wdh3m5qWyzCGTpSG1b4p6k (artboards « 01 · Resolve » et « 05 · Apparence claire »).
- **Navigation en bas** avec icônes et libellés, façon barre de pages Resolve, comme dans PANDORA
  (pas d'onglets en haut). **Icônes : celles de la planche PANDORA**, détourées (pas redessinées) :
  `scripts/detourer-icones.py` → `ui/slint/icons/pandora/<nom>.png` (apparence sombre) et
  `<nom>-clair.png` (apparence claire) ; composant `Icon` de `theme.slint`. Les icônes absentes de
  la planche restent celles d'ARKLIGHT (`ui/slint/icons/*.svg`).
- **Timeline** : en-têtes de pistes à gauche, séparés en familles VIDÉO / LUMIÈRE / AUDIO,
  avec muet (M), solo (S) et verrou par piste, comme dans DaVinci Resolve.
- Panneaux modulables (déplacer, redimensionner, réduire, masquer, espaces de travail sauvegardés)
  et détachables sur un autre écran (ex. simulateur 3D sur un écran, programme sur l'autre).
- Vocabulaire des médias repris de Resolve : « Générer un média optimisé », « Générer un média proxy »,
  « Utiliser le média optimisé si disponible », « Gestion des médias ».

## V0 — Socle : validée (28/11/2026, voir `essais/BILAN.md`)

Objectif : un clip vidéo et un PAR synchronisés sur un BPM, 1 h sans décrochage.

1. ✅ Protocole UI ↔ moteur : `docs/PROTOCOLE.md`, crate `protocol/`.
2. ✅ Moteur : horloge maître + tap tempo (`clock.rs`), fils séparés relancés s'ils plantent (`main.rs`).
3. ✅ Art-Net 1 univers via `arklight-net` ; PAR pris dans la bibliothèque d'`arklight-core`
   (Astera AX9, mode DIM RGB par défaut) qui flashe sur chaque temps (`dmx.rs`).
4. ✅ Clip HAP (Hap, Hap Alpha, Hap Q, Hap R) calé sur le tempo, plein écran sur le 2e écran
   (`video/`). Clip de test : `--make-test-clip`. Pas d'encodeur HAP sur ce PC (pas de ffmpeg).
5. ✅ UI reliée au moteur (`ui/src/engine_link.rs`) : transport, BPM, TAP, noir, état DMX/vidéo ;
   lance le moteur s'il ne répond pas.
6. Socle commun : ✅ traduction FR/EN, ✅ réglages mémorisés (langue, apparence) ;
   ✅ mise à jour automatique : crate `common/` (`arkane-common`), page Réglages ; dépôt des versions
   à confirmer (`ui/src/updates.rs`, `SOURCE`).
7. ✅ Test d'endurance d'1 h (3e passage) : horloge ±2 ms, DMX 44 Hz sans perte, vidéo sans retard,
   mémoire stable. Relancer : `.\scripts\essai-v0.ps1 -Endurance 3600` + `scripts/surveillance.py`.

## V1 — Timeline : validée (28/11/2026, `scripts/validation-v1.py` 11/11)

Plan et tranches : `docs/V1_PLAN.md`. Fait :
- ✅ Modèle de show (`protocol/src/show.rs`, JSON) : 4 pistes vidéo, 2 lumière, audio ; clips
  vidéo, cues lumière (fixe, flash, pulsation, strobe), patterns, marqueurs, patch ; HTP / LTP.
- ✅ Moteur : show préparé à côté puis basculé (`engine/src/show.rs`) ; « aller à » ; 4 couches
  vidéo composées avec leur opacité (`video/output.rs`) ; cues et patterns sur les projecteurs
  patchés ; priorités Windows et anti-veille en lecture (`priority.rs`).
- ✅ Patterns à pas 16/32/64 sur 1/2/4 mesures, lignes « trigger » ou « gate », posés dans la
  timeline comme des blocs répétés ; page Séquenceur (`ui/slint/sequencer.slint`).
- ✅ MIDI clock en entrée (`engine/src/midi_clock.rs`, entrées d'`arklight-midi`), bouton INT / MIDI ;
  MIDI learn (boutons → actions, rangés dans le show, page Réglages).
- ✅ Interface : timeline (`ui/slint/timeline.slint`) : règle en mesures avec marqueurs, tête de
  lecture, zoom (Ctrl + molette), clic pour se placer ; ajouter, glisser, rogner, supprimer clips et
  cues, couleur et effet des cues ; muet / solo / verrou ; ouvrir / enregistrer (`ui/src/show_view.rs`).
- ✅ Icônes détourées de la planche PANDORA (`docs/design/pandora/`, `ui/slint/icons/pandora/`) ;
  logo : celui d'ARKLIGHT (choix de Matthieu).
- Morceau de démo : `shows/demo-morceau.json` ; essai : `.\scripts\essai-v1.ps1`.
- ✅ Page Médias (`ui/slint/media.slint`) : médias du show, infos lues par la crate `media-probe/`
  (`arklight-live-media`, en-têtes QuickTime partagés avec le moteur), « Générer un média
  optimisé » (HAP Q par FFmpeg ; FFmpeg absent de ce PC : non essayé).
- ✅ Fondus d'entrée et de sortie des clips vidéo et des cues (`fade_in` / `fade_out`, en temps).
- Validation : `scripts/validation-v1.py` (joue le morceau de démo en entier et vérifie le DMX envoyé).

## V2 — Live : validée (29/11/2026, `scripts/validation-v2.py` 11/11, voir `essais/BILAN.md`)

Plan et tranches : `docs/V2_PLAN.md`. Fait :
- ✅ Grille live (vue Session façon Ableton) : `Show::scenes`, `Show::live` (cases), `Show::quantize`
  (`protocol/src/show.rs`). Chaque piste suit la timeline, une case ou rien (`engine/src/live.rs`) ;
  lancements quantifiés (aucune, temps, mesure, 4 mesures) qui basculent vidéo et DMX au même temps ;
  scène = toutes ses cases (les pistes sans case s'arrêtent) ; « Retour à la timeline ».
- ✅ Masters toujours visibles (pages Timeline et Live) : vidéo, lumière, strobe et flash maintenus, noir.
- ✅ Page Live (`ui/slint/live.slint`) : grille, scènes, cases en attente qui clignotent, inspecteur
  (créer, couleur, effet, fondu, média, pattern, supprimer). Grille de démo dans `shows/demo-morceau.json`.
- ✅ Enregistrement live → timeline (`set_record`) : chaque passage devient un bloc, la plage est écrasée.
- ✅ Tablette : page web + WebSocket servis par le moteur (`engine/src/web.rs`, `engine/web/tablette.html`,
  port 47811, actions seulement) ; OSC en entrée (`engine/src/osc.rs`, port 8000, adresses `/arklight/…`).
- ✅ Ableton Link (`engine/src/link.rs`) : **implémentation native du protocole** (la bibliothèque
  d'Ableton est GPLv2) ; vérifiée entre deux participants ARKLIGHT, **pas encore avec un vrai
  logiciel Link** (à essayer avec Ableton Live ou Rekordbox).
- Protocole version 3 (`docs/PROTOCOLE.md`). Essai : `.\scripts\essai-v2.ps1`.
- ✅ Validation : set improvisé de 30 min, 242 lancements sur la division, vidéo et DMX sans retard.
  Le lecteur vidéo prépare aussi les images juste avant et après chaque bascule de case et bord de
  clip (`PreparedShow::video_edges`) : une image très courte avant une bascule passait sinon entre
  deux pas de la prévision.
- Avant un vrai show : endurance de 8 h, essai sur un vrai node Art-Net, un vrai contrôleur MIDI,
  une vraie tablette en Wi-Fi et un vrai logiciel Link.

## V3 — Mapping : faite (29/11/2026, `scripts/validation-v3.py` 10/10)

Plan : `docs/V3_PLAN.md`. Chaîne de sortie : couches → **canvas** → **surfaces** (zone du canvas
déformée par 4 coins ou grille, fondus de bords) → **sorties** (une fenêtre plein écran par
écran), masques par sortie, mire de calage (`set_test_pattern`).
- ✅ Modèle `protocol/src/mapping.rs` (homographie, grille Catmull-Rom, mur de télés).
- ✅ Moteur : maillages et masques préparés au chargement (`engine/src/video/mapping.rs`), rendu en
  deux étages (`video/output.rs`, `mapping.wgsl`), plusieurs fenêtres de sortie ; rendu de
  contrôle sans projecteur : `arklight-live-engine --show S --mapping-test DOSSIER`.
- ✅ Page Mapping (`ui/slint/mapping.slint`, `ui/src/mapping_view.rs`).
- Démo : `shows/demo-mapping.json`. Reste : essai sur un vrai volume avec un vrai projecteur ;
  calibrage par caméra (pas de caméra ici).

## V4 — Lumière avancée : faite (29/11/2026, `scripts/validation-v4.py` 14/14)

Plan : `docs/V4_PLAN.md`. Projecteurs de la bibliothèque d'ARKLIGHT (y compris à pixels) ou
définis dans le show (`Show::fixture_types` : lyres, matrices, `show:<id>`), multi-univers,
pan / tilt 16 bits, effets répartis (chenillard, vague, aléatoire, décalage), couleur fixe /
arc-en-ciel / vidéo (pixel mapping) / palette, mouvements des lyres, correction de couleur.
- Moteur : `engine/src/dmx.rs` (patch généralisé), `show.rs` (`light_at` avec pixels),
  `video/colors.rs` + `thumb.wgsl` (canvas réduit relu sans attendre, palette).
- Page Lumière : `ui/slint/lighting.slint`, `ui/src/lighting_view.rs` (patch, plan en direct, cue choisi).
- Démo : `shows/demo-lumiere.json`. Reste : essai sur de vrais projecteurs ; simulateur 3D.

## V5 — Ouverture : faite (29/11/2026, `scripts/validation-v5.py` 10/10)

Plan : `docs/V5_PLAN.md`. Show à deux logiciels synchronisés (Link, OSC, Art-Net).
- Entrée audio et analyse (`engine/src/audio.rs` : waveIn, bandes, attaques, tempo, phase) ;
  horloge AUDIO ; cues réactifs au son (`fx.audio`).
- Sortie OSC (`/arklight/beat`, `/bar`, `/bpm`, `/scene/N`) et entrée Art-Net fusionnée HTP
  (`engine/src/network.rs`, `Show::network`) ; `actions::apply_remote` : pas d'écho, tempo OSC
  ignoré quand une autre source mène l'horloge.
- Interface : Réglages (entrée audio), page **Sorties** (`ui/slint/outputs.slint`), page
  **Simulateur 3D** (`ui/slint/simulator.slint`, `ui/src/simulator.rs` : `arklight-render` dans la
  carte graphique de Slint, projecteurs de la bibliothèque calculés par `arklight-core` à partir
  des trames DMX du moteur, commande `watch_dmx`).
- Open source : `LICENSE`, `NOTICE`, `CONTRIBUTING.md`, README bilingue, « Made with Slint ».
- Démo : `shows/demo-ouverture-a.json` et `-b.json`. Reste : vraie table de mixage, vrai logiciel
  Link, deux ordinateurs en réseau.
- Micro de l'ordinateur comme entrée (sans carte son), signal en dB, alerte « aucun son reçu » ;
  filtre anti-bruit et anti-foule (`Analyzer::clean`, activé par défaut, `set_audio_filter`).
- Installeur : `installer/arklight-live.iss` (Inno Setup, sur le modèle d'ARKLIGHT), textes
  `installer/legal/`, pages par `scripts/installer_pages.py` (importe l'outil d'ARKLIGHT sans le
  modifier). L'interface ouvre un show donné en argument (`arklight-live.exe show.json`).

## Retours d'essai du build 0.6.0 : faits (30/11/2026)

Interface refaite d'après les retours de Matthieu (références : `memory/interface-references`) :
- Couleurs de PANDORA (thème « Noir » et « Clair », `docs/THEME.md`) ; barre des menus Fichier /
  Édition / Lecture / Affichage / Pages ; **raccourcis réglables** (`ui/src/shortcuts.rs`, défauts
  de FilmCraft + Final Cut, Ctrl+pavé ± pour le zoom ; page Raccourcis clavier) ; annuler /
  rétablir (`show_view::undo`) ; Suppr / Retour arrière au lieu des boutons « Supprimer » ;
  clics droits partout (`ContextMenuArea`).
- **Page Projets** façon PANDORA (`ui/src/projects.rs`, `Documents\ARKLIGHT LIVE\<Nom>\`, vignette
  prise sur la sortie) ; icône Projets détourée de celle de PANDORA (`scripts/icone-projets.py`).
- **Timeline** : navigation de FilmCraft (molette verticale, Maj+molette, Ctrl+molette autour du
  pointeur, barre de défilement, suivi page par page en lecture), rognage sans tremblement et
  rognage du début, chutier et effets à gauche, inspecteur à droite (`ui/slint/panels.slint`,
  `ui/src/inspector.rs`), pistes ajoutées / supprimées, médias glissés depuis le chutier.
- **Moniteurs** Aperçu / Sortie / Simulateur 3D au-dessus de la timeline, de la grille live et du
  séquenceur (`engine/src/monitors.rs`, `ui/src/monitors.rs`, commande `set_preview`).
- **Live** façon Ableton (case qui joue en vert, en attente qui clignote, scène en cours), pistes
  ajoutées depuis la page, chutier et inspecteur repliables, médias glissés dans les cases.
- **Séquenceur** : lignes renommables, lignes vidéo (stroboscope vidéo sur les pas).
- **Médias** façon Resolve (`ui/slint/media.slint`, `ui/src/media_view.rs`) ; FFmpeg cherché aussi
  après une installation par winget, bouton « Installer FFmpeg » (`ui/src/ffmpeg.rs`).
- **Effets vidéo** rendus par le moteur (`VideoClip::effects`, `shader.wgsl`).
- **Sortie vidéo activable** (Affichage → Sortie vidéo, Ctrl+4, mémorisé sous `video_output_on`, coupée par défaut depuis le 08/12 ; interface sans console en release, moteur lancé sans fenêtre, journal dans `moteur.log` du dossier des réglages) : action `set_video_output`,
  moteur lancé avec `--output off` ; sortie coupée, le rendu continue hors écran pour les moniteurs.
- Link fiabilisé : minuteur Windows à 1 ms dans le moteur (`priority.rs`), mesure ratée retentée
  après 2 s ; journal détaillé avec `ARKLIGHT_LINK_TRACE=1`.
- Essais : moteur et interface d'essai sur le port 47850 (`ARKLIGHT_LIVE_PORT`), jamais ceux de
  la version installée ; `ARKLIGHT_LIVE_CLIP=V4:t1` et `ARKLIGHT_LIVE_MONITORS=sim,program`
  choisissent un clip et les sources des moniteurs au lancement.
- Vidéos non HAP (décision du 01/12 : les deux) : lecture directe par FFmpeg en tube
  (`engine/src/video/stream.rs`) et conversion en Hap Q en tâche de fond (`ui/src/optimize.rs`,
  compression HAP d'ArkLight `media-probe/src/hap.rs`, « nom_HAP.mov » à côté de l'original, pris
  par le moteur dès qu'il existe). Tous formats et images (`media-probe/src/ffmpeg.rs`). FFmpeg
  fourni avec ArkLight : `scripts/preparer-ffmpeg.ps1` → `tools\ffmpeg\` (hors git), copié dans
  `ffmpeg\` par le build et l'installeur ; cherché d'abord à côté du programme.
- **Keyframes** façon FilmCraft (11/12) : `Clip::anim` (courbes par paramètre, `protocol/src/anim.rs` : clés en temps depuis
  le début du clip, interpolation linéaire / maintien / douce / entrée / sortie) ; moteur : `PreparedAnim`, `animate_video`,
  `animate_cue` (`engine/src/show.rs`) ; interface : `ui/src/keyframes.rs` (losanges ◆ de l'inspecteur, losanges et courbe
  sur les clips, scinder / rogner gardent les clés, Alt+K, Alt+← / →).
- Clips vidéo façon FilmCraft : transformation, cadrage, fusion (une pipeline par mode dans
  `video/output.rs`), vitesse et lecture à l'envers (`VideoClip`, inspecteur) ; vignettes dans la
  timeline (`ui/src/thumbs.rs`) ; fantôme du dépôt sur les pistes.
- Chutiers : vues Liste / Vignettes avec images, sélection clic / Ctrl / Maj / lasso partagée par
  le panneau Médias et la page Médias (`ui/src/bin_select.rs`, lignes mises à jour sur place pour
  ne pas couper un glisser) ; effets glissés sur un clip ou dans l'inspecteur (`effect:<genre>`).
- Simulateur : choisir / déplacer les projecteurs (`pick` et `outline` d'`arklight-render`, profondeur
  `FixturePatch::depth`), « Plan 2D » (`render_plot` d'`arklight-plot`), écran vidéo au lointain.
- Cues : réglages propres du projecteur (`LightCue::channels`, canaux du mode imposés, `FixtureLook::raw`
  écrit en dernier par `dmx.rs`) ; inspecteur tenu à la largeur de son panneau.
- Mapping façon Advanced Output de Resolume (`ui/slint/mapping.slint`) : écrans › tranches, onglets
  Entrée / Sortie sur les images du moteur, réglages précis de la tranche.
- Séquenceur par piste (décision du 10/12, remplace « un pattern par clip » du 02/12) : `Pattern::lanes` (une
  `Lane` par piste : interrupteur, pas 1 / 0), plusieurs patterns, `Show::sequencer` (joué à l'ouverture),
  `Scene::pattern` (lancé avec la scène, `""` = arrêt) ; moteur : `LiveSnapshot::seq`, `PreparedShow::seq_gain`
  (opacité / intensité × 1 ou 0), action `set_sequencer` ; page `ui/slint/sequencer.slint` + `ui/src/sequencer.rs`.
  Les anciens rythmes par clip sont retirés à l'ouverture (`Show::drop_old_rhythms`) ; les blocs de pattern à lignes
  de couleur restent lus (démo, validation V1) mais ne se créent plus.
- Retours du 10/12 : vignettes dans les cases du Live, tableau de bord du Live (menus déroulants), 16 pistes vidéo
  (`MAX_VIDEO_TRACKS`), faders de la console glissables (lignes mises à jour sur place, `set_rows_in_place`),
  bouton AIODOS qui montre la connexion (« ✓ Connecté », Déconnecter).
- Retours du 11/12 : menus dessinés par Slint (`SLINT_NO_MUDA` posé au début de `main` : un menu natif de Windows figeait
  la boucle de l'interface tant qu'il était ouvert) ; bouton de mode Timeline / Live (`ModeSwitch` de `theme.slint`, action
  `mode_live` : relance la dernière scène jouée) ; « Garder le live » / « Effacer » coupent aussi les cases en cours
  (`show_view::CUTS`) ; tableau de bord du Live sur une ligne (`dash-lines`), grille centrée aux cases élargies ; un nouveau
  pattern joue aussitôt, scènes qui le lancent choisies sous son tableau de bord (♪ sur la scène) ; projecteurs glissés
  (« fixture:<id> », « lib:<id> » : ajouté au patch) sur pistes et cases lumière, la cue visée les reçoit ; listes du panneau
  Projecteurs sans défilement au glisser (sinon le glisser ne part pas) ; faders du simulateur mis à jour sur place.
- Retours du 12/12 : projet ou morceau neuf avec « Scène 1 » et le pattern « A » qui joue (`Show::add_starters`) ; case « + »
  au bout de chaque couche du Live (`NewSceneDrop`, scène `""` → nouvelle scène) ; pistes renumérotées après suppression
  (`Show::renumber_tracks` : cases, lignes, MIDI, macros suivent) ; ligne neuve du séquenceur aux pas allumés (`Pattern::lane_mut`) ;
  horloge AUDIO : BPM suivi aussi à l'arrêt au-dessus de 12 % d'assurance (`audio::FOLLOW_BPM`), calage des temps en lecture
  au-dessus de 25 %, assurance affichée (`audio-sure`).
- Retours du 13/12 (`docs/RETOURS_2026-12-13.md`) : catégorie **Glitch** (13 effets calés sur le tempo, codes 15 à 27 de
  `shader.wgsl` : `warp`, `tint` et échantillons multiples de `fs_main`) ; panneau Effets en menus déroulants
  (`inspector::refresh_effects`, `toggle_effect_group`, noms anglais par `effect_text`) ; effets glissés sur les cases du Live
  (`show_view::live_drop_effect`) et listés dans son inspecteur, qui défile ; grille du Live à gauche avec zoom (`live_zoom`
  mémorisé, Ctrl + molette) ; six scènes au départ ; « Recaler » (`Action::Resync`, `ControlAction::Resync`, OSC
  `/arklight/resync`, Maj+T : saut au début de la mesure la plus proche) ; lignes d'effet du séquenceur (`Lane::effect`,
  `Pattern::fx_lane_mut`, `PreparedShow::seq_effects`) et pas peints d'un glisser ; vue « Détails » du chutier ; mapping :
  « surfaces » au lieu de « tranches », clics droits (`mapping_view::out_context`), surfaces et masques déplacés d'un glisser
  (`Drag::Shift`), masques rectangle / ellipse / dessinés (fermés sur le premier point, point ajouté sur un bord), tracés en
  repère 1600 × 900 (un repère carré déformait les surfaces), murs de télés retirés de la page. **Façade** du mapping
  (`ui/src/facade.rs`, `OutputDef::facade`, ignorée par le moteur) : photo ou webcam (FFmpeg dshow, 5 i/s) en fond de
  l'onglet Sortie, calage par 4 coins (homographie), baguette et « Repérer les éléments » (contours couleur, zones fermées,
  4 coins extrêmes) qui créent des surfaces ; pas de webcam sur ce PC : essayé avec une photo.
- Retours du 14/12 (`docs/RETOURS_2026-12-14.md`) : ouverture sur la page Projets ; copie de secours chaque minute
  (`ui/src/autosave.rs`, `secours.json` du dossier des réglages, proposée après un plantage) ; fenêtre « Quitter » et
  « Faire un don » (dans la fenêtre « Quitter » seulement) reprises d'ARKLIGHT PC (`ui/slint/dialogs.slint`, `commands::ask_quit` / `quit_answer`, croix de la
  fenêtre comprise), bouton ⬆ de mise à jour dans la barre du haut ; Live : bouton stop sur la case qui joue, sélection
  `Theme.select`, inspecteur renommé « Réglages » ; tirettes `HSlider` sans saut (valeur tenue, bouton attrapé) et
  « Échelle » liée ; étiquette « FX » au glisser d'un effet ; séquenceur à 8 pas (`PATTERN_STEPS`) et effets des clips
  d'une piste montrés sous elle (`Show::track_effects`, `fx_lane_mut(.., fill)`, coupés par `seq_effects`) ; mapping :
  sélection multiple (`Sel::more`) ; façade : contraste étiré, seuil par centile, moyenne des images, « Finesse ».
  Deuxième lot : horloge AUDIO sans saut (`audio::Follower`, `Clock::nudge` : rattrapage en douceur, la vidéo ne
  saute plus), images par seconde du moteur et du clip à côté de Lecture (`VideoStatus::clip_*`) ; aperçu d'une scène,
  case ou pattern dans le moniteur Aperçu (`Command::PreviewLive`, `Shared::preview_live_now`, couches `PREVIEW_BASE`
  de `output.rs`, `monitors::live_preview`, « Vers la sortie ») ; bibliothèque de patterns (`ui/src/pattern_lib.rs`,
  `patterns.json`) ; grille du Live à 70 %. Troisième lot : cases du Live glissées d'une place à l'autre
  (`show_view::live_move_slot`, « slot:<id> », Ctrl : copie) ; plus de bouton ❤ (don seulement en quittant) ;
  masque dessiné terminé par clic droit, Entrée ou Échap (`finish_mask`).
- Groupes (`Show::groups`, `LightCue::groups`, `LightCue::target_ids`), palettes (`Show::palettes`),
  patch en série (`lighting_view::patch_series`), moniteur DMX et conflits d'adresses (page Lumière),
  instance unique (`arkane-common::single`).
- Ligne de commande lumière façon Blackout (page Lumière, `lighting_view::parse_command`) : « 1 thru 4 @ 50 »,
  groupes et projecteurs par leur nom, couleurs nommées ou `#hex`, « effacer », « enregistrer » (cue à la tête
  de lecture) ; programmeur du moteur (`set_programmer` / `clear_programmer`, appliqué par `dmx.rs` après le show).
- Palettes de position des lyres (`Show::positions`) : pavé pan / tilt du cue (position fixe ou centre du
  mouvement) et « + » sur la page Lumière ; par leur nom dans la ligne de commande. Panneau « Cue choisi » défilant.
- Macros (`Show::macros`, `engine/src/macros.rs`, fil « macros ») : pas = `ControlAction` + attente en temps ; colonne
  MACROS de la Console (lancer, MIDI par clic droit, pas), `run_macro`, OSC `/arklight/macro/N`.
- Brouillard : canaux `haze` / `fan` (`FixtureDef::hazer`, « + Brouillard » page Lumière) et effet
  `CueEffect::Timer { on, every }` (en temps, réglé en mesures dans l'inspecteur).
- Éditeur de profils (page Lumière, vue « Profils », `lighting_view::edit_profile`) : types définis dans le show
  (`Show::fixture_types`), canaux, valeur au repos, pixels, course pan / tilt, patcher.
- Face avant simulée (page Lumière, vue « Face avant », `ui/src/onboard.rs` + `ui/slint/front_panel.slint`
  repris d'ARKLIGHT) : `arklight-onboard` sur le projecteur reconstruit du patch ; adresse / univers / mode
  reviennent au patch, les autres réglages du menu dans `FixturePatch::onboard`. Télécommandes IR ARC1 / ARC3
  dans la même vue (`onboard::remote`, `apply_ir_key`).
- Assistant IA (panneau « Assistant », Ctrl+7, `ui/src/assistant.rs`, `ui/slint/assistant.slint`) : fournisseurs
  d'`arklight-ai` (AIODOS et Ollama d'abord ; clés API lues dans le coffre d'ARKLIGHT, jamais écrites), outils propres
  au show (`ui/src/ai_tools.rs` : cues, scènes, patch, tempo, marqueurs, groupes, ligne de commande), une étape
  d'annulation par outil ; conversation sur un fil à part, outils sur le fil de l'interface. Dictée ORAKLE
  (`arkane-common::orakle`, bouton « Dicter »).
- « Générer une loop » (bouton « Loop IA… » du chutier, `ui/src/loop_gen.rs`) : Seedance 2.0 par fal.ai, clé lue chez
  PANDORA (`%LOCALAPPDATA%\PANDORA\data\config.json`) ou `FAL_KEY` ; **payant**, coût affiché, rien ne part sans
  « Générer (payant) » ; la vidéo va dans « Loops IA » à côté du show, rejoint les médias, convertie en Hap Q.
- Objets de scène (`Show::stage_objects`, modèles de la bibliothèque d'objets d'ARKLIGHT) : simulateur « + Objet… »,
  choisis / glissés / tournés comme les projecteurs (`simulator::objects`, `OBJECT_KINDS`).
- Setlist (`ui/src/setlist.rs`, menu « Setlist », sélecteur dans la barre du haut) : un projet = plusieurs morceaux
  (un show chacun, ordre dans `setlist.json`) au même plateau (`Show::copy_rig_from`, `Show::new_song`) ;
  morceau suivant / précédent (Ctrl+Alt+→ / ←) : le morceau quitté est enregistré, le suivant envoyé au moteur.
- Nouveautés de chaque version (`arkane-common::news`, `ui/src/news.rs`, notes `ui/notes/nouveautes_fr.md` et
  `whats_new_en.md`) : **à chaque nouvelle version, écrire l'entrée FR et EN** (un essai vérifie qu'elle est en tête).
- Console (bouton Console, Ctrl+6, `ui/slint/console.slint`), en panneau du bas des pages Timeline et Live comme celle du
  simulateur (décision du 11/12, hauteur `console_height` mémorisée) : un fader par piste (niveau en
  direct dans le moteur, `set_track_level`) et les réglages de l'élément choisi. MIDI learn de tout
  par clic droit (global `MidiLearn` de `theme.slint`, `LearnArea`, `MidiTag`) : `ControlAction`
  vise aussi scènes, cases, pistes et faders ; CC continus et fronts dans `engine/src/midi_clock.rs`.
- Fait après l'installeur du 30/11 (pas encore dans un installeur) : fondus dessinés en diagonale,
  FFmpeg de PANDORA détecté (sans HAP), dépôt depuis l'explorateur à l'endroit visé (`ui/src/os_drop.rs`),
  vidéos non HAP acceptées, sélection multiple du stockage Médias, média optimisé utilisé par le moteur.

## Installeur 0.7.0 : construit (03/12/2026)

`target\installer\ARKLIGHT-LIVE-Setup-0.7.0.exe` (45 Mo, FFmpeg compris), encore sous le nom
« ARKLIGHT LIVE » (choix de Matthieu) ; programmes « release » validés par `validation-v1.py` (11/11).
Pas installé sur ce PC. Construire depuis Bash (`powershell -File scripts/construire-installeur.ps1`) :
lancé avec `*>` sous PowerShell 5.1, le texte de cargo sur stderr arrête le script.
Reste : mise sur GitHub (option A, `docs/GITHUB.md`) avec le feu vert de Matthieu, puis renommage
en « ArkLight » 2.0.0 ; Bluetooth et plans de tournage d'ARKLIGHT avec la fusion.

## Installeur 2.0.0 : construit (08/12/2026, reconstruit le 12/12, le 14/12 avec les retours du 13/12 et la façade, le 14/12 avec les deux lots du 14/12, puis le 15/12 avec le troisième lot ; publié sur GitHub le 15/12)

`target\installer\ARKLIGHT-Setup-2.0.0.exe` (reconstruit le 12/12 avec les retours du 11/12 et les menus qui suivent l'apparence), après le portage S1 à S9 ; programmes « release » compilés dans `target\dist\release\` (pas `target\release\`),
validés par `validation-v1.py` (11/11). Nom « ARKLIGHT » en majuscules dans le programme (titre de la fenêtre…),
« ArkLight » dans l'installeur et le menu Démarrer (ARKLIGHT 1.0 reste installé à côté). Release **v2.0.0 publiée** le 15/12 (à la demande de Matthieu) sur
`22eme-Arkane/ARKLIGHT` avec l'installeur : ARKLIGHT 1.0 et ArkLight la proposent en mise à jour. Reste : le site 22eme Arkane.

## Portage d'ARKLIGHT PC dans le simulateur : en cours (03/12/2026)

Décision de Matthieu : tout ARKLIGHT PC dans la page Simulateur, avant l'installeur 2.0.0, la
poussée sur GitHub et le site. Plan et lots S1 à S9 : `docs/SIMULATEUR_PLAN.md`.
- ✅ S1 : scène ARKLIGHT dans le show (`Show::stage`, `ui/src/stage.rs`), éditée par le `Document`
  d'ARKLIGHT, patch synchronisé (le patch reste la vérité du DMX).
- ✅ S2 : bibliothèque et liste Scène (`ui/src/sim_panels.rs`, `ui/slint/sim_left.slint`, icônes
  `ui/slint/icons/lib/`) ; textes Rust traduits par `ui/src/lang.rs`.
- ✅ S3 : inspecteur d'ARKLIGHT (`ui/src/sim_inspector.rs`, `ui/slint/sim_inspector.slint`) ; textes des
  données d'ARKLIGHT traduits par son dictionnaire (`ui/data/arklight-en.json`, `lang::t`).
- ✅ S4 : vue 3D (outils Déplacer / Tourner / Aimant, ambiance, Affichage…, étiquettes, plein écran F11).
- ✅ S5 : grip et décor (cadres, toiles, drapeaux, pieds, caméras…) ; « Voir par la caméra » (C).
  Essais : reconstruire aussi le moteur (`cargo build -p arklight-live-engine`), sinon un ancien moteur
  renvoie le show sans `stage` et les réglages de la scène semblent ne pas tenir.
- ✅ S6 : éditeur de plan 2D d'`arklight-plot` (`ui/src/plan2d.rs`, `ui/slint/sim_plan.slint`) : formes, textes,
  cotes, hauteur 3D (volume dans la vue 3D), fond et cartouche, image de fond calée (`Underlay::floor3d`),
  « Imprimer / PDF » (plan + liste du matériel + patch, feuille HTML ouverte dans le navigateur).
- ✅ S7 : console canal par canal (`ui/src/sim_console.rs`, actions moteur `set_console` / `release_console`,
  par-dessus le programmeur), entrée sACN (`Show::network.sacn_in`, `network::sacn_in`), copier / couper /
  coller de la scène, « Adresses… » (`sim_panels::readdress`). RDM pas porté (voir le plan).
- ✅ S8 : séquences et plans (`ui/src/sim_plans.rs`, `arklight_core::plans`) : le plan ouvert est dans le patch,
  les autres attendent dans `Show::stage` ; exemples d'ARKLIGHT en shows (`shows/exemple-*.json`, régénérés par
  `cargo test -p arklight-live-ui make_examples -- --ignored`), Fichier › Ouvrir un exemple ; outils de scène
  d'`arklight-ai` dans l'assistant (`ai_tools::run_stage_tool`), « Plan dessiné… » (`ui/src/picture.rs`, HEIC).
- ✅ S9 : contrôleur MIDI d'ARKLIGHT sur la page Simulateur (`ui/src/sim_midi.rs`, bouton « MIDI » ; réglages dans
  `midi-simulateur.json` du dossier des réglages) : le moteur garde les entrées et relaie notes et CC (`watch_midi`) ;
  clavier AZERTY dessiné dans Raccourcis clavier (`shortcuts::keyboard`). Bluetooth : quand ARKLIGHT l'aura fini.

## V6 — Fonctions avancées : en partie faite (29/11/2026)

Bilan complet (fait / pas fait et pourquoi) : `docs/V6_PLAN.md`.
- ✅ Titrage (`engine/src/video/title.rs`, `Title` dans `protocol/src/show.rs`, « + Titre » dans la
  timeline) ; ✅ pilote automatique (`engine/src/autopilot.rs`, page Live) ; ✅ détection des
  frappes (`Levels::kick`, réactivité « Frappes ») ; ✅ crossfader A / B et decks (V2).
- Pas faits (matériel, services ou chantiers à part) : IA des frappes, éditeur à nœuds et ISF,
  loops PANDORA, reconnaissance du style / morceau, caméra de profondeur, reconstruction 3D,
  Spout / NDI, Pro DJ Link, enregistrement de la sortie, animations de paramètres, Dashboard,
  hot cues, panneaux détachables.

## Commandes

```
cargo run -p arklight-live-engine -- --help    # moteur (options : clip, sortie, Art-Net, tablette, OSC, Link…)
cargo run -p arklight-live-ui                   # interface (lance le moteur s'il ne tourne pas)
cargo test --workspace
.\scripts\essai-v0.ps1                         # essai V0 : clip de test + PAR + interface
.\scripts\essai-v1.ps1                         # essai V1 : morceau de démo + interface
.\scripts\essai-v2.ps1                         # essai V2 : grille live + interface (page Live), -Link pour Ableton Link
python scripts/surveillance.py 3600 journal.txt # surveillance d'un test d'endurance (moteur lancé avec --artnet 127.0.0.1)
python scripts/validation-v1.py rapport.txt     # validation V1 (moteur lancé avec --show shows/demo-morceau.json --artnet 127.0.0.1)
python scripts/validation-v2.py 1800 rapport.txt # validation V2 : set improvisé de 30 min (moteur : --show shows/demo-morceau.json --artnet 127.0.0.1 --output window --web 127.0.0.1:47811 --osc 127.0.0.1:8000)
cargo test -p arklight-live-engine -- --ignored link  # Link sur de vraies sockets (boucle locale)
python scripts/validation-v3.py shows/demo-mapping.json rapport.txt 120  # validation V3 (mapping)
python scripts/validation-v4.py rapport.txt 30   # validation V4 (pixel mapping, lyres, multi-univers)
python scripts/validation-v5.py rapport.txt      # validation V5 : deux moteurs liés (Link, OSC, Art-Net), build release
.\scripts\construire-build.ps1                  # build de test : dist\ARKLIGHT-LIVE-<version>\ et .zip (lanceurs, démos, LISEZ-MOI)
.\scripts\construire-installeur.ps1             # installeur Inno Setup (comme ARKLIGHT) : target\installer\ARKLIGHT-LIVE-Setup-<version>.exe
```

## Autres références

- FilmCraft / ArtCraft (MIT/Apache 2.0) : `..\_eXterne\artcraft-main\artcraft-main`. L'éditeur de montage
  (`frontend/libs/components/video-editor`, dérivé d'OpenCut) est en **TypeScript** : on en reprend les
  mécaniques (sélection, raccourcis, ripple, import), pas le code. La lecture vidéo en Rust
  (`artcraft-native/src/backend/video.rs`) passe par FFmpeg en tube (images RGBA).
- PANDORA : module des fournisseurs d'IA (Seedance…) à partager pour « Générer une loop ».
- QLC+ (timeline lumière), Chataigne (séquencement MIDI/OSC/DMX), Open Fixture Library.
