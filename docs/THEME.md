# Apparences

Deux apparences dès la V0, au choix (bouton « Clair / Sombre » de la barre du bas, puis Réglages) :

- **Resolve** (par défaut) : anthracite, accent orange, sur le modèle de DaVinci Resolve.
- **Studio clair** : gris chaud clair, accent bleu, pour préparer un show en journée.

Maquettes : https://claude.ai/artifact/Wdh3m5qWyzCGTpSG1b4p6k
(artboards « 01 · Resolve » et « 05 · Apparence claire »).
Code : `ui/slint/theme.slint` (global `Theme`, propriété `light`).

## Couleurs

| Rôle | Resolve | Studio clair | Propriété Slint |
|---|---|---|---|
| Fond | `#1f1f22` | `#e7e5df` | `bg` |
| Panneau | `#28282b` | `#f5f4f0` | `panel` |
| Panneau 2 | `#303034` | `#ffffff` | `panel-2` |
| Bordure | `#3b3b40` | `#d2cfc6` | `line` |
| Texte | `#e6e6e8` | `#1d1c1a` | `text` |
| Texte discret | `#a0a0a7` | `#5f5c55` | `muted` |
| Accent | `#e8833a` | `#2f5bd3` | `accent` |
| Accent 2 | `#4f86d9` | `#d9622b` | `accent-2` |
| Clip vidéo (texte) | `#3d6fb0` (`#ffffff`) | `#c8d5f6` (`#14244f`) | `video-clip`, `video-clip-text` |
| Clip lumière (texte) | `#2f8a7c` (`#ffffff`) | `#f6d9bf` (`#4a230c`) | `light-clip`, `light-clip-text` |
| Piste audio | `#a0a0a7` | `#8a867c` | `audio-track` |

## Typographie

- Interface : **Inter**, 12 px par défaut, 10–11 px pour les libellés.
- Valeurs, timecodes, BPM : **JetBrains Mono**.

## Structure de la fenêtre

- Barre du haut (44 px) : nom, transport, BPM, position, TAP.
- Zone de travail : panneaux modulables (à venir).
- Barre d'état (24 px).
- **Barre de navigation en bas (64 px)**, façon barre de pages DaVinci Resolve, comme dans PANDORA :
  langue à gauche ; pages en groupes séparés d'un trait (Médias, Timeline, Live, Séquenceur |
  Lumière, Mapping, Simulateur | Sorties) ; apparence et réglages à droite.
  Icône 22 px au-dessus d'un libellé de 10 px ; page active à la couleur d'accent.
- Icônes : celles d'ARKLIGHT (`arklight-desktop/ui/icons`), traits fins blancs teintés par le thème ;
  copies dans `ui/slint/icons/`.

## Timeline

- En-têtes de pistes à gauche (230 px), séparés en trois familles avec leur couleur :
  **VIDÉO**, **LUMIÈRE**, **AUDIO**.
- Chaque piste : code (V1, L2, P1, A1…), nom, boutons **M** (muet), **S** (solo) et **verrou**,
  comme dans DaVinci Resolve. Une piste muette est estompée.
- Formes : rayon 4 px (Resolve) ou 6 px (clair), bordures 1 px, pistes de 32 px (audio 44 px).
