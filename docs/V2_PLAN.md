# V2 — Live : plan de travail

Cahier des charges : « Grille live, scènes, quantification ; enregistrement live vers timeline ;
Ableton Link ; interface tablette ». **Validation : un set improvisé de 30 min.**
Chaque tranche est jouable avant de passer à la suivante.

## Principes

- Modèle Arrangement / Session d'Ableton : la **timeline** et la **grille live** partagent les
  mêmes pistes, clips, cues et patterns. Une colonne de la grille = une piste ; une ligne = une
  **scène**.
- Chaque piste suit, à tout instant, soit la **timeline**, soit **une case de la grille**, soit
  rien (**arrêtée**). Lancer une case reprend la main sur la timeline pour cette piste ;
  « Retour à la timeline » la rend, toujours quantifié.
- **Quantification** des lancements : aucune, au temps, à la mesure (par défaut), toutes les
  4 mesures. Le lancement est calculé en temps musical : la vidéo, la lumière et le DMX
  basculent au même temps, sans fil supplémentaire.
- L'état live (qui joue quoi) est un petit bloc copiable, lu par les boucles temps réel sans
  allocation ; les cases sont préparées à l'avance avec le show (clips ouverts, cibles du patch).
- **Masters** toujours visibles : vidéo (opacité générale), lumière (intensité générale),
  noir, strobe et flash (maintenus tant que le bouton est appuyé). Le noir l'emporte sur tout.
- Toute commande (souris, MIDI, OSC, tablette) reste une **action** du moteur.

## Tranches

| # | Contenu | Jouable quand… |
|---|---|---|
| ✅ 1 | Modèle : scènes, cases de la grille (`live`), quantification ; moteur : lancement quantifié des cases et des scènes, arrêt, retour à la timeline, masters | une scène lancée bascule vidéo et lumière sur la mesure |
| ✅ 2 | Page Live de l'interface : grille, lancement des scènes, cases en attente qui clignotent, création et réglage des cases, masters | on improvise à la souris |
| ✅ 3 | Enregistrement d'une performance live dans la timeline (écrase la plage jouée, puis s'édite) | un set joué se retrouve en blocs dans la timeline |
| ✅ 4 | Interface tablette (page web servie par le moteur, WebSocket) et OSC en entrée (TouchOSC, Open Stage Control) | on lance les scènes depuis une tablette |
| ✅ 5 | Ableton Link : le tempo et la phase suivent la session Link (Rekordbox, Traktor, Ableton) ; implémentation native du protocole (pas de GPL), vérifiée entre deux participants ARKLIGHT, pas encore avec un vrai logiciel Link | le tempo suit un DJ sur Link |
| ✅ 6 | Validation : set improvisé de 30 min (`scripts/validation-v2.py`, 11/11 le 29/11/2026, `essais/BILAN.md`) | critère V2 |
