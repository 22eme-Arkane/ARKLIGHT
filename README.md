# ARKLIGHT LIVE

> Nom provisoire.

Logiciel de live vidéo et de lumière construit sur une timeline calée sur la musique.
Il réunit le VJing (type Resolume), le pilotage lumière (type Blackout) et le montage
sur timeline (type DaVinci Resolve), avec un séquenceur à pas (16 / 32 / 64), du mapping
de projection et un simulateur 3D repris d'ARKLIGHT.

Projet de 22ème Arkane. Outil dédié aux shows de Matthieu, publié en open source plus tard.
Français et anglais.

## Documents de référence

- **Cahier des charges** (document vivant) : https://claude.ai/artifact/Nqn1m9CEe8Mc95SCJfmxwq
- **Maquettes d'interface** (piste retenue : « Resolve ») : https://claude.ai/artifact/Wdh3m5qWyzCGTpSG1b4p6k
- `docs/THEME.md` : couleurs et typographie de l'interface.
- `CLAUDE.md` : règles de travail pour Claude Code.

## Architecture

Workspace Rust, deux programmes qui communiquent en local :

| Dossier   | Programme              | Rôle |
|-----------|------------------------|------|
| `engine/` | `arklight-live-engine` | Moteur : horloge, rendu vidéo, mapping, sortie DMX, entrées MIDI/OSC, Ableton Link, page tablette |
| `ui/`     | `arklight-live`        | Interface Slint : timeline, séquenceur, grille live, éditeurs, simulateur |
| `protocol/` | `arklight-live-protocol` | Messages entre l'interface et le moteur (`docs/PROTOCOLE.md`) |

Si l'interface plante, le moteur continue de jouer le show.
Les modules d'ARKLIGHT (3D, DMX, MIDI, IA…) sont réutilisés depuis le dossier voisin `..\ARKLIGHT PC`.

## Construire

Prérequis : [Rust](https://rustup.rs) 1.92 ou plus récent.

```
cargo run -p arklight-live-engine -- --help
cargo run -p arklight-live-ui
cargo test --workspace
```

Essai de la V0 (clip HAP de test + PAR Art-Net + interface) : `.\scripts\essai-v0.ps1`.
Essai de la V1 (morceau de démo joué depuis la timeline) : `.\scripts\essai-v1.ps1`.
Essai de la V2 (grille live, tablette, OSC, Ableton Link) : `.\scripts\essai-v2.ps1`.

## Feuille de route

Voir le cahier des charges : V0 Socle → V1 Timeline → V2 Live → V3 Mapping → V4 Lumière avancée
→ V5 Ouverture → V6 Fonctions IA et avancées.
