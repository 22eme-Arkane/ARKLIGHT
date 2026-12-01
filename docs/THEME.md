# Apparences

Deux apparences dès la V0, au choix (bouton « Clair / Sombre » de la barre du bas, puis Réglages) :

- **Sombre** (par défaut) : les gris neutres du thème « Noir » de PANDORA (un peu plus foncés que
  ceux de Resolve, jamais un noir pur), accent orange ; choix de Matthieu (29/11/2026).
- **Studio clair** : gris chaud clair, accent bleu, pour préparer un show en journée.

Maquettes : https://claude.ai/artifact/Wdh3m5qWyzCGTpSG1b4p6k
(artboards « 01 · Resolve » et « 05 · Apparence claire »).
Code : `ui/slint/theme.slint` (global `Theme`, propriété `light`).

## Couleurs

| Rôle | Sombre (PANDORA « Noir ») | Clair (PANDORA « Clair ») | Propriété Slint |
|---|---|---|---|
| Fond | `#111111` | `#e8ebf4` | `bg` |
| Panneau | `#171717` | `#f0f2f9` | `panel` |
| Champ, bouton | `#202020` | `#dde1ee` | `panel-2` |
| Survol, troisième niveau | `#282828` | `#d0d5e8` | `panel-3` |
| Séparateur | `#2c2c2c` | `#b8c0d8` | `line` |
| Bordure de bouton | `#363636` | `#8e9abf` | `line-bright` |
| Texte | `#e6ecf5` | `#12152a` | `text` |
| Texte secondaire | `#989898` | `#3a4068` | `muted` |
| Texte éteint | `#4b4b4b` | `#5e6898` | `dim` |
| Accent vert émeraude (tête de lecture, actif, sélection, masters) | `#10b981` | `#047857` | `accent` |
| Erreur, muet, masque | `#ff4f6a` | `#cc2840` | `accent-2` |
| En attente | `#4ecdc4` | `#2fa89f` | `teal` |
| Bouton principal | `#7c6bff` | `#5e4edc` | `violet` |
| Joue en ce moment | `#3ddc97` | `#1a8a55` | `green` |
| Clip vidéo | `#35609e` | `#b9c8f0` | `video-clip` |
| Clip lumière | `#2a7a75` | `#bfe6e2` | `light-clip` |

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
