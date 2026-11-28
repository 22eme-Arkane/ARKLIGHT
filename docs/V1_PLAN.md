# V1 — Timeline : plan de travail

Cahier des charges : « Timeline en mesures, 4 pistes vidéo + 2 pistes lumière ; patterns
16/32/64 pas ; MIDI learn ; MIDI clock et tap tempo ». **Validation : un morceau entier joué
depuis la timeline.** Chaque tranche est jouable avant de passer à la suivante.

## Principes

- Le **show** (fichier JSON lisible, versionnable) est le modèle commun : défini dans la crate
  `protocol/` (`show.rs`), utilisé par l'interface et le moteur.
- L'interface édite le show et l'envoie au moteur (`set_show`). Le moteur **prépare tout à côté**
  (ouverture des clips, patch) puis **bascule d'un coup** : jamais de chargement dans les boucles
  de rendu ou DMX. Show invalide ou clip illisible : l'ancien reste en place.
- Positions et durées en **temps** (beats, fractionnaires) : la timeline suit le tempo. Le
  timecode viendra comme simple affichage.
- Priorités lumière : HTP pour l'intensité, LTP pour le reste (cahier des charges).

## Tranches

| # | Contenu | Jouable quand… |
|---|---|---|
| ✅ 1 | Modèle de show (pistes V1–V4, L1–L2, audio de référence, clips vidéo, cues lumière, marqueurs, patch de projecteurs) ; enregistrement / ouverture ; action « aller à » (seek) ; le moteur joue la timeline : clip de la piste vidéo la plus haute, cues lumière sur les projecteurs patchés | on pose deux clips et deux cues, on lance, ça suit |
| ✅ 2 | Timeline dessinée : règle en mesures, tête de lecture, zoom, clic pour se placer, clips et cues glissés / rognés avec aimantation au temps, marqueurs de structure | on monte un morceau à la souris |
| ✅ 3 | Composition des 4 couches vidéo (opacité) ; fondus d'entrée et de sortie des clips et des cues | 4 pistes superposées à 60 i/s en 1080p |
| ✅ 4 | Patterns 16/32/64 pas (lignes : cue, flash, couleur ; trigger / gate), blocs de patterns posés et répétés dans la timeline ; page Séquenceur | strobe sur 5 et 13, flash vidéo sur le 1 |
| ✅ 5 | MIDI clock en entrée (horloge maître esclave) ; MIDI learn sur les actions (`arklight-midi`) | le tempo suit une table de mixage |
| ✅ 6 | Page Médias : import, infos HAP, « Générer un média optimisé » (si FFmpeg présent) | un dossier de clips importé |
| ✅ 7 | Validation : un morceau entier joué depuis la timeline (`scripts/validation-v1.py`, 11/11), puis endurance 1 h | critère V1 |

Repoussé (proposé pour la V1 dans le cahier des charges, à valider) : proxy, hot cues et
boucles, panneaux détachables multi-écrans.
