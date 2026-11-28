# Bilan des essais — 28/11/2026

## V0 — Socle : validée

Critère : un clip et un PAR synchronisés sur un BPM, 1 h sans décrochage.

| Passage | Version | Résultat |
|---|---|---|
| 1 (`endurance-v0-2026-11-28.txt`) | première | 1 h sans plantage, horloge dérive max 10 ms ; mais 110 trames DMX en retard (jusqu'à 128 ms) pendant des compilations, et sortie vidéo masquée à partir de 17 min. Corrigé : priorités Windows (`engine/src/priority.rs`), détection de sortie masquée. |
| 2 (`…-b.txt`) | priorités | DMX : 1 trame en retard (26 ms) malgré les compilations. Mais PC mis en veille 3 h au milieu, et blocs « sans fin » de la démo limités à 33 min (vidéo noire, PAR éteint ensuite). Corrigé : anti-veille en lecture, blocs vraiment sans fin, surveillance du contenu (PAR qui flashe, clip affiché). |
| 3 (`…-c.txt`) | complète | **Validé** : 60 min, horloge dérive max 2 ms, 158 400 trames DMX à 44 Hz, 0 erreur, 1 trame en retard de 4 ms (26,8 ms), Art-Net écart max 50 ms, vidéo 844 600 images dont 0 en retard, jamais noire ; mémoire stable (478 → 496 Mo, plate de 30 à 60 min). |

## V1 — Timeline : validée

Critère : un morceau entier joué depuis la timeline.
`scripts/validation-v1.py` sur `shows/demo-morceau.json` (40 mesures à 124 BPM) : **11/11**
(intro bleue en fondu, montée en pulsation, strobe, drop avec pattern, outro en fondu, noir final,
DMX sans retard, vidéo sans retard, Art-Net sans trou). Rapport : `validation-v1-2026-11-28.txt`.
Interface vérifiée à l'écran (timeline, séquenceur, médias, réglages).

## Limites connues

- « Générer un média optimisé » (FFmpeg) jamais essayé : FFmpeg absent de ce PC.
- MIDI clock et MIDI learn testés avec des messages simulés, pas avec un vrai appareil.
- Art-Net essayé en local (127.0.0.1), pas encore sur un vrai node ni un vrai projecteur.
- Endurance de 8 h exigée avant un vrai show : pas encore faite.
