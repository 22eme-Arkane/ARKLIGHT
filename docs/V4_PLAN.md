# V4 — Lumière avancée : plan de travail

Cahier des charges : « Lyres, générateurs d'effets, éditeur de fixtures matricielles, pixel
mapping, multi-univers ». **Validation : projecteurs matriciels pilotés par la vidéo.** Fonctions
proposées pour la V4 : extraction de palette, harmonies de couleur, calibrage colorimétrique des
projecteurs.

## Principes

- La bibliothèque de projecteurs d'ARKLIGHT (`arklight-core`) reste la référence, y compris ses
  projecteurs à pixels (tubes Astera Titan, Helios, Hyperion…) : elle n'est pas modifiée.
- Les projecteurs absents de la bibliothèque (lyres, matrices et barres génériques) sont définis
  **dans le show** (`Show::fixture_types`, `protocol/src/lighting.rs`) et patchés comme
  `show:<id>` : canaux du projecteur (pan, pan fin, tilt, tilt fin, gradateur, RVBW, strobe,
  zoom, roue de couleurs, gobo, vitesse, valeurs fixes) et canaux répétés par pixel (colonnes ×
  lignes).
- Patch : univers Art-Net par projecteur (plusieurs univers envoyés à chaque trame), position sur
  le plan de scène, zone du canvas lue par le pixel mapping, correction de couleur (gains R, V, B).
- Cues : nouveaux effets (chenillard, vague, aléatoire) et réglages avancés (`fx`) : **décalage**
  de l'effet entre les projecteurs visés, **couleur** fixe, arc-en-ciel, **vidéo** (pixel mapping :
  chaque pixel prend la couleur de sa case de la zone du canvas ; un projecteur d'une seule
  couleur prend la moyenne de sa zone) ou **palette** de la vidéo ; **mouvement** des lyres
  (position, cercle, huit, balayage), décalé lui aussi.
- Couleurs de la vidéo : la sortie réduit le canvas à 128 × 72 sur la carte graphique (moyenne de
  8 × 8 échantillons par point) et le relit sans attendre, ~30 fois par seconde
  (`engine/src/video/output.rs`, `thumb.wgsl`) ; la boucle DMX ne fait que des moyennes sur cette
  petite image (`video/colors.rs`). Palette : 5 couleurs dominantes (k-moyennes), deux fois par
  seconde, dans son propre fil.

## Tranches

| # | Contenu | Fait |
|---|---|---|
| ✅ 1 | Modèle : projecteurs du show (lyre, matrice), patch enrichi, effets, `CueFx`, mouvements, harmonies | tests |
| ✅ 2 | Moteur : patch généralisé (bibliothèque et show, pixels), pan / tilt 16 bits, multi-univers, effets répartis, mouvements, pixel mapping, palette, correction de couleur | tests (tube Titan 16 pixels, matrice, lyre) |
| ✅ 3 | Page Lumière : patch (ajout de PAR, lyre, matrice, tube ; adresse, univers, zone du canvas, correction), plan de scène en direct (couleurs, point visé des lyres, déplacement à la souris), cue choisi (effets, décalage, couleur, mouvement), palette et harmonies | à l'écran |
| ✅ 4 | Validation `scripts/validation-v4.py` : mire de contrôle dans le canvas (`--test-card`) → chaque pixel de la matrice 8×4 et des deux tubes 16 pixels à sa case ; lyres en chenillard et en cercle (16 bits), décalées ; deux univers ; vraie vidéo : pixels qui suivent le clip, palette | 14/14 |

Show de démonstration : `shows/demo-lumiere.json` (PAR, 4 lyres, matrice 8×4, 2 tubes Titan, sur
2 univers).

## Reporté

- Éditeur graphique complet des projecteurs du show (canal par canal) : les types courants (lyre,
  matrice) sont créés d'un clic ; le reste se règle dans le fichier show.
- Simulateur 3D (`arklight-render`) : la page Lumière montre un plan 2D en direct.
- Essai sur de vrais projecteurs (lyres, matrices) : pas de matériel ici.
