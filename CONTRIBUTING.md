# Contribuer à ARKLIGHT LIVE / Contributing

*(English below)*

ARKLIGHT LIVE sert en show : **il ne doit jamais planter en live**. Toute contribution respecte
d'abord cette règle.

## Règles

- **Moteur (`engine/`)** : pas de `unwrap()`, `expect()` ni `panic!` dans ce qui tourne pendant le
  show ; rien de lourd (fichier, décodage, grosse allocation) dans les boucles de rendu et DMX :
  tout est préparé à l'avance. Repli : clip illisible → dernière image ; commande manquante →
  DMX figé sur son dernier état.
- **Interface (`ui/`)** : jamais de temps réel critique ; jamais de couleur en dur dans les
  `.slint` (passer par `Theme`) ; textes en français avec `@tr(...)` et leur traduction anglaise
  dans `ui/translations/en/LC_MESSAGES/arklight-live-ui.po`.
- **Code** : identifiants en anglais, commentaires et documentation en français. Vocabulaire :
  `Show`, `Track`, `VideoClip`, `LightCue`, `Pattern` / `Step`, `Scene`, `Fixture`, `Surface`,
  `Action`.
- **Protocole** : tout changement des messages entre l'interface et le moteur est décrit dans
  `docs/PROTOCOLE.md` (et le numéro de version augmenté s'il casse la compatibilité).
- **ARKLIGHT** : ses modules sont utilisés comme dépendances (dossier voisin `../ARKLIGHT PC`) ;
  ne pas les copier dans ce dépôt.

## Vérifier avant de proposer

```
cargo test --workspace
cargo clippy --workspace
```

Pour une modification du moteur, relancer la validation de la version concernée
(`scripts/validation-v1.py` à `validation-v5.py`, voir `CLAUDE.md`) et, avant un vrai show, un
test d'endurance (`scripts/essai-v0.ps1 -Endurance 3600`, 8 h pour un show).

---

ARKLIGHT LIVE is used on stage: **it must never crash during a show**. Every contribution
respects that rule first.

- **Engine**: no `unwrap()`, `expect()` or `panic!` on show paths; nothing heavy (file loading,
  decoding, large allocations) in the render and DMX loops.
- **UI**: no real-time work; no hard-coded colours in `.slint` files (use `Theme`); French
  strings wrapped in `@tr(...)` with their English translation in the `.po` file.
- **Code**: English identifiers, French comments and docs.
- **Protocol** changes are documented in `docs/PROTOCOLE.md`.
- Run `cargo test --workspace` and the relevant validation script before submitting.
