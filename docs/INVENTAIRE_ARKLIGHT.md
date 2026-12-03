# Inventaire : ARKLIGHT (version PC, Rust) → ArkLight

Source : `..\ARKLIGHT PC\rust` (choix de Matthieu, 01/12/2026). ARKLIGHT n'est jamais modifié :
ses crates sont des dépendances (`Cargo.toml`, `[workspace.dependencies]`), et les mécaniques
de l'application (`arklight-desktop`) sont reprises en appelant ses crates, ou extraites dans
`common/` (`arkane-common`) quand il faut les partager.

État au 02/12/2026. Légende : ✅ repris · 🔧 en partie · ⏳ pas encore.

## Crates d'ARKLIGHT

| Crate | Rôle | Dans ArkLight |
|---|---|---|
| `arklight-core` | bibliothèque de projecteurs (cinéma compris), moteur lumière, DMX, console | ✅ patch, modes DMX, `look_to_values` (blanc, teinte), canaux propres des cues, simulateur |
| `arklight-render` | rendu 3D (projecteurs, faisceaux, ombres), sélection | ✅ simulateur, `pick` / `outline` (choisir, déplacer), écran vidéo (`FloorImage`) |
| `arklight-net` | Art-Net, sACN, RDM | ✅ Art-Net (moteur) ; ⏳ sACN et RDM non proposés dans l'interface |
| `arklight-midi` | entrées MIDI | ✅ MIDI clock, MIDI learn de tout (console, boutons) |
| `arklight-plot` | plan de feu 2D, exports | ✅ « Plan 2D » du simulateur, exports PDF / PNG / SVG / liste du matériel / patch / MVR |
| `arklight-ai` | fournisseurs d'IA, assistant | ✅ fournisseurs, AIODOS, coffre des clés d'ARKLIGHT (lu seulement) pour l'assistant d'ArkLight (`ui/src/assistant.rs`, outils propres au show `ui/src/ai_tools.rs`) |
| `arklight-onboard` | faces avant simulées (Astera…), télécommandes IR | ✅ faces avant (page Lumière, vue « Face avant », `ui/src/onboard.rs`) ; ✅ télécommandes IR ARC1 / ARC3 (même vue) |
| `arklight-ble` | Bluetooth LE (fausse AsteraBox) | ⏳ reporté (02/12) : dans ARKLIGHT, l'AsteraBox attend encore les captures d'une vraie boîte (seul le profil d'essai « écho » répond) ; à reprendre quand elle fonctionnera |

## Mécaniques de l'application (`arklight-desktop`)

| Fonction d'ARKLIGHT | Dans ArkLight | Proposé |
|---|---|---|
| Mise à jour automatique (`update.rs`) | ✅ `common/` | — |
| Traduction FR / EN (`i18n.rs`, `.po`) | ✅ même mécanique | — |
| Raccourcis réglables, clavier dessiné (`shortcuts.rs`) | ✅ raccourcis réglables (page Raccourcis) ; 🔧 sans le clavier AZERTY dessiné | reprendre le clavier dessiné |
| Projets (`projects.rs`) | ✅ page Projets façon PANDORA | — |
| Instance unique (`single.rs`) | ✅ `arkane-common::single` (un second lancement passe son show à la fenêtre ouverte) | — |
| Nouveautés à chaque version (`news.rs`) | ✅ `arkane-common::news` + fenêtre « Nouveautés » (au lancement, Fichier › Nouveautés de la version) ; notes `ui/notes/` | à écrire à chaque version (FR et EN) |
| Liste Scène : groupes, recherche, tri, conflits de patch (`scene_panel.rs`) | 🔧 onglet Projecteurs (patch + bibliothèque, recherche) ; ✅ alerte de conflits d'adresses (page Lumière) ; ✅ groupes de projecteurs (visés par les cues) | groupes de projecteurs (utiles aux cues) et alerte de conflit d'adresses |
| Inspecteur du projecteur, face avant simulée (`inspector.rs`, `onboard_panel.rs`) | 🔧 inspecteur des cues (couleur, canaux propres) ; ✅ face avant simulée (page Lumière, « Face avant ») : menu, touches, molettes, voyants ; adresse / univers / mode reviennent au patch | — |
| Console canal par canal (`console_panel.rs`) | 🔧 « Réglages du projecteur » des cues (8 canaux imposés) ; la Console d'ArkLight règle les pistes | — |
| Plan 2D : outils de dessin, image de fond, cartouche (`plot_view.rs`) | 🔧 plan, choisir / déplacer, exports, ✅ image de fond (« Fond de plan… », aussi dans les exports) ; pas d'outils de dessin | — |
| Séquences et plans (`plans.slint`) | ✅ setlist (02/12) : un projet = plusieurs morceaux (un show chacun, `setlist.json`), même plateau (`Show::copy_rig_from`, `new_song`) ; menu « Setlist », morceau précédent / suivant (Ctrl+Alt+← / →) | les plans d'ARKLIGHT (tournage) restent à reprendre avec la fusion |
| Objets de scène : grip, décor, personnages, véhicules | ✅ `Show::stage_objects` : 18 modèles de la bibliothèque d'ARKLIGHT (praticable, escalier, colonne, rideau, flight-case, pied de micro, guitare, piano, musiciens…) dans le simulateur (« + Objet… », choisir, glisser, tourner, supprimer) et le plan | — |
| Assistant IA (`ai_panel.rs`, `arklight-ai`) | ✅ panneau « Assistant » (Ctrl+7, pages Timeline et Live) : programme le show (cues, scènes, patch, tempo, marqueurs, groupes, ligne de commande), chaque action annulable ; essayé avec Ollama (qwen2.5:7b) | ✅ « Générer une loop » préparé (bouton « Loop IA… » du chutier, `ui/src/loop_gen.rs`) : Seedance 2.0 par fal.ai avec la clé de PANDORA, coût affiché, aucune génération lancée pendant les essais |
| Dictée et commande vocale par ORAKLE (`dictation.rs`, `voice.rs`) | ✅ mécanique dans `arkane-common::orakle` ; bouton « Dicter » de l'assistant (texte écrit dans la demande, à relire) ; non essayé en vrai (ORAKLE non lancé ici) | — |
| Images importées, HEIC… (`picture.rs`) | ⏳ | avec l'image de fond du plan |
| Télécommandes IR Astera (`remote.rs`) | ✅ ARC1 / ARC3 sous la face avant (projecteur choisi ou tous les Astera) | — |
| Bluetooth AsteraBox (`ble_panel.rs`) | ⏳ | spécifique tournage, à garder pour la fusion |
| Moniteur DMX (tiroir du bas) | ✅ page Lumière, onglet « Moniteur DMX » (512 canaux en direct, projecteurs teintés, clic : le projecteur du canal) | — |

## Ce qu'ArkLight a en plus (à garder dans la fusion)

Timeline musicale, grille Live, séquenceur à pas, vidéo (HAP, FFmpeg, effets, mapping), Ableton
Link, OSC, tablette, entrée audio, console de pistes et masters, MIDI learn de tout.

## Ordre proposé

1. Instance unique, moniteur DMX, alerte de conflits d'adresses (sûreté en show).
2. Groupes de projecteurs (cues sur un groupe), image de fond du plan.
3. Face avant et télécommandes Astera, Bluetooth (le volet « tournage » de la fusion).
4. Assistant IA, dictée ORAKLE, « Générer une loop » (avec PANDORA).
5. Séquences et plans, objets de scène (quand la fusion des deux programmes sera décidée).
