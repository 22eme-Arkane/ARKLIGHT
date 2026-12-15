<p align="center">
  <img src="assets/banner.png" alt="ARKLIGHT" width="820">
</p>

<p align="center">
  <b>Live vidéo et lumière sur une timeline calée sur la musique</b> · Windows · FR / EN · Apache 2.0<br>
  <a href="https://github.com/22eme-Arkane/ARKLIGHT/releases/latest"><b>⬇ Télécharger ARKLIGHT 2.0</b></a>
  · <a href="#arklight--arklight-2-english">English</a>
</p>

<p align="center">
  <img src="assets/captures/timeline.jpg" alt="Timeline avec les moniteurs Aperçu et Sortie" width="900">
</p>

# ArkLight — ARKLIGHT 2

> ArkLight (ARKLIGHT 2.0) absorbe ARKLIGHT : live vidéo et lumière sur timeline musicale, avec les
> projecteurs d'ARKLIGHT et leurs menus.
>
> **Ce dépôt est celui d'ARKLIGHT.** Depuis le 03/12/2026, sa branche `main` est ArkLight
> (ARKLIGHT 2.0). **ARKLIGHT 1.0 (version PC précédente) reste dans la branche
> [`ancienne-version`](https://github.com/22eme-Arkane/ARKLIGHT/tree/ancienne-version)** ; ses
> Releases (dont la 1.0.0) restent téléchargeables.

Logiciel Windows de live vidéo et de lumière construit sur une timeline calée sur la musique.
Il réunit le VJing (grille live), le pilotage lumière DMX et le montage sur timeline (façon
DaVinci Resolve), avec un séquenceur à pas (16 / 32 / 64), du mapping de projection, du pixel
mapping et un simulateur 3D repris d'ARKLIGHT. Français et anglais. Licence Apache 2.0.

*English version below.*

## Ce qu'il sait faire

- **Timeline** : pistes vidéo, lumière et audio (muet, solo, verrou), clips vidéo HAP calés sur
  le tempo, cues lumière (fixe, flash, pulsation, strobe, chenillard, vague, aléatoire), patterns
  à pas, marqueurs, fondus.
- **Live** : grille de cases et de scènes, lancements quantifiés (temps, mesure, 4 mesures),
  masters (vidéo, lumière, strobe, flash, noir), enregistrement du live dans la timeline.
- **Tempo** : horloge interne, tap tempo, MIDI clock, Ableton Link (protocole natif), suivi du
  tempo détecté sur une entrée audio.
- **Mapping** : canvas, surfaces déformées (4 coins ou grille), fondus de bords, masques,
  plusieurs sorties plein écran, mire de calage.
- **Lumière** : bibliothèque de projecteurs d'ARKLIGHT ou projecteurs définis dans le show
  (lyres, matrices), multi-univers Art-Net, pan / tilt 16 bits, mouvements, pixel mapping par la
  vidéo, palette extraite de la vidéo, réactivité au son.
- **Ouverture** : tablette (page web servie par le moteur), OSC en entrée et en sortie, entrée
  Art-Net fusionnée, MIDI learn.
- **Simulateur 3D** : la scène rendue par le moteur 3D d'ARKLIGHT, projecteurs pilotés par les
  trames DMX réellement envoyées.

## Captures

| | |
|---|---|
| ![Grille live](assets/captures/live.jpg) | ![Simulateur 3D](assets/captures/simulateur.jpg) |
| **Live** : grille de cases et de scènes façon Ableton, lancements quantifiés | **Simulateur 3D** : tout ARKLIGHT 1.0, piloté par le DMX réellement envoyé |
| ![Mapping](assets/captures/mapping.jpg) | ![Lumière](assets/captures/lumiere.jpg) |
| **Mapping** : surfaces déformées, masques, plusieurs sorties | **Lumière** : patch, plan en direct, ligne de commande, palette tirée de la vidéo |

![Séquenceur](assets/captures/sequenceur.jpg)
**Séquenceur** : une ligne par piste du Live, patterns lancés par les scènes.

## Architecture

Workspace Rust, deux programmes qui communiquent en local :

| Dossier   | Programme              | Rôle |
|-----------|------------------------|------|
| `engine/` | `arklight-live-engine` | Moteur : horloge, vidéo, mapping, DMX, MIDI/OSC/Link/audio, page tablette |
| `ui/`     | `arklight-live`        | Interface Slint : timeline, séquenceur, live, lumière, mapping, simulateur |
| `protocol/` | `arklight-live-protocol` | Messages interface ↔ moteur et format du show (`docs/PROTOCOLE.md`) |
| `media-probe/` | `arklight-live-media` | Lecture des en-têtes de médias (QuickTime, HAP) |
| `common/` | `arkane-common` | Mécaniques communes avec ARKLIGHT (mise à jour automatique) |

Si l'interface plante, le moteur continue de jouer le show. Les modules d'ARKLIGHT (3D, projecteurs,
DMX, MIDI, IA, plan de feu, faces avant) sont pris dans la branche `ancienne-version` de ce dépôt.

## Construire

Prérequis : [Rust](https://rustup.rs) 1.92 ou plus récent. Cargo va chercher les modules
d'ARKLIGHT dans la branche `ancienne-version`. Pour travailler aussi sur ARKLIGHT, copier
`.cargo/config.toml.exemple` en `.cargo/config.toml` : ils sont alors pris dans le dossier voisin
`..\ARKLIGHT PC`.

```
cargo run -p arklight-live-engine -- --help
cargo run -p arklight-live-ui
cargo test --workspace
```

Essais : `.\scripts\essai-v0.ps1` à `essai-v2.ps1` ; validations : `scripts/validation-v1.py` à
`validation-v5.py` (voir `CLAUDE.md`). Bilan des essais : `essais/BILAN.md`.

## Documents

- Cahier des charges : https://claude.ai/artifact/Nqn1m9CEe8Mc95SCJfmxwq
- `docs/PROTOCOLE.md` (protocole et format du show), `docs/THEME.md` (apparences),
  `docs/V1_PLAN.md` à `docs/V6_PLAN.md` (plans des versions).
- `CONTRIBUTING.md` : règles pour contribuer.

---

# ArkLight — ARKLIGHT 2 (English)

> **This is the ARKLIGHT repository.** Since December 3, 2026 its `main` branch is ArkLight
> (ARKLIGHT 2.0). **ARKLIGHT 1.0, the previous PC version, lives
> on in the [`ancienne-version`](https://github.com/22eme-Arkane/ARKLIGHT/tree/ancienne-version)
> branch**; its Releases (1.0.0 included) stay available.

Windows software for live video and lighting built around a music-synced timeline. It combines
VJing (live clip grid), DMX lighting control and timeline editing (DaVinci Resolve style), with a
16/32/64 step sequencer, projection mapping, pixel mapping and a 3D simulator taken from ARKLIGHT.
French and English interface. Apache 2.0 license.
[Download the latest version](https://github.com/22eme-Arkane/ARKLIGHT/releases/latest) — screenshots
are in the French section above (timeline, live grid, 3D simulator, mapping, lighting, sequencer).

- **Engine** (`arklight-live-engine`) plays the show — master clock, HAP video, mapping, Art-Net,
  MIDI, OSC, Ableton Link (native protocol implementation), audio analysis, tablet web page — and
  keeps playing if the interface closes or crashes.
- **Interface** (`arklight-live`, Slint) edits and drives the show through a local socket
  (`docs/PROTOCOLE.md`).

Build with Rust 1.92+ (`cargo run -p arklight-live-ui`); Cargo fetches the ARKLIGHT modules from the
`ancienne-version` branch (copy `.cargo/config.toml.exemple` to `.cargo/config.toml` to use a sibling
`..\ARKLIGHT PC` checkout instead). See `CONTRIBUTING.md` for the stability rules.
