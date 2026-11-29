# V3 — Mapping : plan de travail

Cahier des charges : « Surfaces, déformation coins et grille, masques, multi-sorties, mur de
télés ». **Validation : projection mappée sur un volume réel.** Sans vidéoprojecteur sur
l'ordinateur de développement, la validation se fait par un rendu de contrôle vérifié pixel par
pixel, plus un essai en direct avec toutes les sorties ; l'essai sur un vrai volume reste à faire.

## Principes (cahier des charges, « Sorties vidéo et mapping de projection »)

La chaîne de sortie a trois étages :

1. **Composition** : les couches (pistes vidéo, grille live) sont mixées dans le **canvas**, une
   image de travail de résolution libre (1920×1080 par défaut, `Show::mapping.canvas`).
2. **Découpage et mapping** : des zones du canvas sont envoyées vers des **surfaces**, chacune
   déformée par **4 coins** (perspective exacte, homographie) ou par une **grille** de points
   (courbe douce Catmull-Rom) pour les surfaces courbes et les volumes ; **masques** dessinés
   (cache noir, ou « garde l'intérieur ») ; **fondu des bords** (edge blending) pour raccorder deux
   projecteurs qui se recouvrent ; **mire de calage** sur toutes les sorties.
3. **Sorties physiques** : une fenêtre plein écran par sortie de la carte graphique (écran choisi
   ou « auto » : le 2e écran). Un show sans mapping garde une sortie qui montre tout le canvas.

Les maillages (32×32 carreaux par surface) et les masques (rastérisés en 960 px de large) sont
calculés au chargement du show (`engine/src/video/mapping.rs`) ; la boucle de rendu ne fait que
les dessiner (`engine/src/video/output.rs`, `mapping.wgsl`).

## Tranches

| # | Contenu | Fait |
|---|---|---|
| ✅ 1 | Modèle : canvas, sorties, surfaces (zone source, 4 coins ou grille, opacité, fondus), masques, mur de télés (`protocol/src/mapping.rs`) | 15 tests (homographie exacte et lignes droites, grille qui passe par ses points, mur de télés) |
| ✅ 2 | Moteur : canvas, sorties multiples (fenêtres plein écran), surfaces, masques, fondus de bords, mire de calage (`set_test_pattern`) | rendu de contrôle `--mapping-test` |
| ✅ 3 | Page Mapping de l'interface : sorties, écran de chaque sortie, surfaces et masques, coins / points de grille tirés à la souris, zone du canvas déplacée et redimensionnée, points de masque ajoutés au clic, murs 2×2 et 3×3, mire | à l'écran |
| ✅ 4 | Validation `scripts/validation-v3.py` : chaque case de la mire de contrôle à sa place sur chaque sortie (calcul indépendant en Python), fond et masques noirs ; essai en direct (sorties ouvertes, cadence, aucune image en retard, DMX régulier) | 10/10 |

Show de démonstration : `shows/demo-mapping.json` (un volume à deux faces en perspective, un
bandeau courbe, le masque du DJ ; un mur de 2×2 télés).

## Reporté

- Calibrage automatique par caméra (proposé V3) : pas de caméra sur l'ordinateur de développement.
- Simulateur 3D (proposé V3) : avec la V4 (projecteurs, `arklight-render`).
- Masque automatique du DJ par caméra de profondeur : V6.
