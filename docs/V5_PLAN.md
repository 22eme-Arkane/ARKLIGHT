# V5 — Ouverture : plan de travail

Cahier des charges : « Ouverture » — **entrée audio et réactivité au son, sortie OSC, entrée
Art-Net, préparation open source**. **Validation : un show à deux logiciels synchronisés.**
Fonctions proposées pour la V5 : horloge qui suit la musique, enregistrement de la sortie,
effets ISF, Spout / NDI, Pro DJ Link / StageLinQ.

## Principes

- Rien de ce qui arrive de l'extérieur ne peut bloquer le show : chaque entrée (audio, OSC,
  Art-Net) a son fil, relancé s'il plante ; une entrée muette est simplement ignorée.
- L'audio est analysé dans le moteur (pas d'aller-retour avec l'interface) et seulement si
  l'utilisateur l'a demandé (bouton des Réglages, option `--audio`, horloge AUDIO).
- Deux ARKLIGHT (ou ARKLIGHT et le logiciel d'un autre) se suivent par trois liens
  indépendants : Ableton Link (tempo et phase), OSC (temps, mesures, scènes), Art-Net (lumière).

## Tranches

1. ✅ Entrée audio (`engine/src/audio.rs`) : capture waveIn, analyse (bandes avec gain
   automatique, attaques par flux spectral, tempo par autocorrélation avec préférence autour de
   120 BPM, phase) ; essais unitaires sur des signaux synthétiques (96 à 174 BPM, à moins de
   1 BPM ; phase à moins de 25 ms).
2. ✅ Horloge AUDIO (`ClockSource::Audio`) et réactivité des cues (`fx.audio`).
3. ✅ Sortie OSC et entrée Art-Net (`engine/src/network.rs`), réglées dans le show (`network`) ;
   `apply_remote` : un message reçu ne repart pas (pas de boucle) ; tempo OSC ignoré quand une
   autre source mène l'horloge.
4. ✅ Interface : Réglages (entrée audio, niveaux, tempo détecté), bouton d'horloge
   INT → MIDI → LINK → AUDIO, page Lumière (réactivité au son du cue), page **Sorties** (vidéo,
   Art-Net, OSC sortant, Art-Net entrant, Link, tablette).
5. ✅ Page **Simulateur 3D** : moteur de rendu d'ARKLIGHT (`arklight-render`) dans la carte
   graphique de l'interface ; les projecteurs de la bibliothèque sont calculés par le moteur
   lumière d'ARKLIGHT à partir des trames DMX réellement envoyées (`watch_dmx`) ; lyres et
   matrices du show dessinées d'après leur état.
6. ✅ Open source : `LICENSE` (Apache 2.0), `NOTICE`, `CONTRIBUTING.md`, README bilingue,
   « Made with Slint » dans Réglages.
7. ✅ Validation (`scripts/validation-v5.py`) : deux moteurs sur le même ordinateur (A et B), liés
   en Link, OSC et Art-Net sur la boucle locale. **10/10** (`essais/validation-v5-2026-11-29.txt`).

## Fonctions proposées : où elles en sont

- Horloge qui suit la musique : faite (horloge AUDIO).
- Enregistrement de la sortie vidéo, effets ISF, Spout / NDI, Pro DJ Link / StageLinQ : voir
  `docs/V6_PLAN.md` (ce qui a été fait et ce qui demande du matériel ou des bibliothèques absentes
  de ce PC).

## Reste à essayer avec du vrai matériel

Entrée audio sur une vraie table de mixage pendant un set ; Link avec Ableton Live ou Rekordbox ;
OSC et Art-Net entre deux ordinateurs en réseau (pare-feu de Windows à autoriser).
