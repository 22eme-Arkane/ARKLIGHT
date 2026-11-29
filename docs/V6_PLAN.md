# V6 — Fonctions IA et avancées : bilan

Cahier des charges, V6 : « IA de reconnaissance des frappes, pilote automatique, éditeur
d'effets à nœuds, titrage, génération de loops via PANDORA, reconnaissance du style (local) et
du morceau (en ligne), masque automatique du DJ par caméra de profondeur, reconstruction 3D
d'une façade ou d'une scène à partir de photos ». Ce document reprend aussi les fonctions
proposées pour les versions précédentes et pas encore faites.

## Fait

| Fonction | Où | Vérifié par |
|---|---|---|
| **Titrage** : clip de texte sur une piste vidéo (police de Windows, ombre portée, taille, hauteur, couleur, fondus), dessiné au chargement du show et composé comme une couche ; « + Titre » et réglages dans la timeline | `protocol/src/show.rs` (`Title`), `engine/src/video/title.rs`, `ui/slint/timeline.slint` | test `title_is_drawn_centered` ; titre d'ouverture du morceau de démo vu sur la sortie |
| **Pilote automatique** : scènes enchaînées au début de chaque phrase (4, 8 ou 16 mesures), lancées un temps avant pour tomber pile ; avec l'entrée audio, la scène suit l'énergie (calme → première scène, fort → dernière), jamais deux fois la même ; les logiciels liés suivent (OSC) | `engine/src/autopilot.rs`, action `set_autopilot`, page Live | test `choice_follows_energy_and_never_repeats` ; essai réel : 7 scènes lancées pile sur les mesures |
| **Détection des frappes** (proposée en V5) : grosse caisse repérée sur la montée des basses ; réactivité « Frappes » des cues | `engine/src/audio.rs` (`Levels::kick`) | test `detects_each_kick` (≥ 90 % des frappes à 50 ms près, ≤ 2 fausses) |
| **Crossfader A / B et decks** (proposés en V2) : chaque piste vidéo sur le deck A, B ou aucun ; crossfader dans les masters, OSC `/arklight/crossfade` | `Masters::deck_gain`, page Live | test `crossfader_gains` |
| **Réactivité audio** (proposée en V2) : niveau, basses, médiums, aigus, frappes | V5 | tests de `audio.rs` |
| **Simulateur 3D** (proposé en V3) : lumières ; la projection du canvas sur le décor n'y est pas | page Simulateur | test `library_fixtures_follow_dmx` |
| **Masque fixe autour du DJ** (proposé en V3) : masques dessinés par sortie | page Mapping (V3) | validation V3 |
| **Edge blending** (V3/V5) : fondus de bords des surfaces | V3 | validation V3 |
| **Horloge qui suit la musique** | horloge AUDIO (V5) | tests de `audio.rs` |

## Pas fait, et pourquoi

| Fonction | Raison | Ce qu'il faudrait |
|---|---|---|
| IA de reconnaissance des frappes | la détection classique ci-dessus suffit sur de la musique électronique ; un modèle demanderait des données d'entraînement | jeu d'enregistrements annotés, modèle ONNX léger |
| Éditeur d'effets à nœuds, effets ISF | gros chantier (graphe, compilation de shaders GLSL → WGSL, interface) | naga (frontal GLSL), page d'édition dédiée |
| Génération de loops via PANDORA | appels payants des fournisseurs d'IA bloqués ici (choix de Matthieu) ; module de PANDORA à partager | accord sur le module partagé et le budget |
| Reconnaissance du style (local) et du morceau (en ligne) | modèle ou service externe (empreinte audio) | choix du service, clé d'API |
| Masque du DJ par caméra de profondeur, calibrage du mapping par caméra | pas de caméra sur ce PC | caméra (Kinect, RealSense) et essais sur place |
| Reconstruction 3D à partir de photos | photogrammétrie : chantier à part | bibliothèque dédiée, jeu de photos |
| Spout / NDI | partage de textures DirectX 11 (Spout) ; SDK propriétaire (NDI) | interop wgpu ↔ D3D11 ; licence NDI |
| Pro DJ Link / StageLinQ | protocoles des platines, invérifiables sans platine | platines Pioneer ou Denon pour les essais |
| Enregistrement de la sortie | encodeur vidéo absent (pas de FFmpeg ici) | FFmpeg, ou encodeur HAP maison (DXT) |
| Préparation d'un set DJ (analyse des morceaux, sections) | décodage des fichiers audio (MP3, AAC…) absent | bibliothèque de décodage (Symphonia) |
| Animations de paramètres, Dashboard | non commencés ; la page tablette sert de tableau de bord en attendant | courbes d'automatisation dans la timeline |
| Hot cues et boucles, médias proxy | non commencés | — |
| Panneaux modulables et détachables | Slint ne gère pas encore les fenêtres détachables simplement | fenêtres secondaires Slint |

Ces fonctions restent au cahier des charges ; aucune n'est nécessaire pour jouer un show.
