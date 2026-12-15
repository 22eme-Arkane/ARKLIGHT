# Remplacer ARKLIGHT par cette version sur GitHub

Décision de Matthieu (02/12/2026) : **même dépôt** (`22eme-Arkane/ARKLIGHT`), cette version
devient la branche principale, **l'ancienne est gardée** dans une branche, les Releases restent
en ligne. Tout est préparé ici ; **rien n'est poussé sans son feu vert**.

## État actuel

| | ARKLIGHT (version PC) | ArkLight (ce dossier) |
|---|---|---|
| Dossier | `..\ARKLIGHT PC` | `..\ARKLIGHT LIVE` |
| Dépôt | `github.com/22eme-Arkane/ARKLIGHT`, `main` = « ARKLIGHT 1.0.0 : réécriture en Rust » | pas encore de dépôt distant |
| Mise à jour automatique | lit les Releases de `22eme-Arkane/ARKLIGHT` | lit `22eme-Arkane/ARKLIGHT-LIVE` (`ui/src/updates.rs`, `SOURCE`) |
| Lien entre les deux | — | crates d'ARKLIGHT par **chemin local** (`../ARKLIGHT PC/rust/crates/…`) |

Le dernier point est le seul vrai obstacle : un dépôt dont `main` est ArkLight ne se compile plus
chez quelqu'un qui le clone seul, puisque les crates d'ARKLIGHT n'y sont plus.

## Fait le 03/12/2026 (feu vert de Matthieu)

1. ✅ Branche `ancienne-version` créée dans le dépôt ARKLIGHT, au commit de `main` d'ARKLIGHT 1.0
   (`1da1e87`) ; tag `v1.0.0` et Releases inchangés.
2. ✅ Crates d'ARKLIGHT en dépendance git vers `ancienne-version` (`Cargo.toml`) ;
   `.cargo/config.toml.exemple` pour les prendre dans le dossier voisin. Un clone neuf se compile seul.
3. ✅ README : le dépôt est celui d'ARKLIGHT, l'ancienne version est dans `ancienne-version`.
4. ✅ Historique d'ARKLIGHT fusionné (`merge -s ours`), `main` du dépôt = ARKLIGHT LIVE.
5. ✅ Mise à jour automatique (`SOURCE` = `22eme-Arkane/ARKLIGHT`) et Release v2.0.0 publiée le 15/12/2026 avec `ARKLIGHT-Setup-2.0.0.exe`. Avant : avec le renommage en « ArkLight »
   (l'installeur 0.7.0 garde le nom « ARKLIGHT LIVE », choix du 03/12).

## Marche à suivre (dans l'ordre)

1. **Garder l'ancienne version** : dans `..\ARKLIGHT PC`, créer la branche `ancienne-version` à
   partir de `main` et la pousser. Les tags et les Releases ne bougent pas.
   ```
   git -C "..\ARKLIGHT PC" branch ancienne-version main
   git -C "..\ARKLIGHT PC" push origin ancienne-version
   ```
2. **Dépendances vers ARKLIGHT** (option A choisie le 02/12/2026) : passer les chemins locaux du
   `Cargo.toml` racine à la branche `ancienne-version` du dépôt, avec un `.cargo/config.toml` non
   versionné (`[patch]`) qui garde les chemins locaux pour travailler.
3. **Remplacer `main` sans réécrire l'historique** : depuis ce dossier, fusionner l'historique
   d'ARKLIGHT en gardant le contenu d'ArkLight (aucun `push --force` : l'historique des deux reste) :
   ```
   git remote add arklight https://github.com/22eme-Arkane/ARKLIGHT.git
   git fetch arklight
   git merge -s ours --allow-unrelated-histories arklight/main -m "ArkLight remplace ARKLIGHT 1.0.0 (ancienne version : branche ancienne-version)"
   git push arklight main
   ```
4. **Mise à jour automatique** : `SOURCE` d'ArkLight → `22eme-Arkane/ARKLIGHT` ; numéroter
   ArkLight **2.0.0** (au-dessus de 1.0.0) pour que l'ARKLIGHT déjà installé propose la nouvelle
   version comme mise à jour. À faire avec l'installeur final, et le renommage (dossier des
   réglages, nom des programmes, installeur).
5. **README** : présenter ArkLight, renvoyer vers la branche `ancienne-version` pour l'ancienne.

## Les crates d'ARKLIGHT : option A choisie (02/12/2026, version 2.0.0)

- **A. Dépendance Git vers `ancienne-version` (recommandé pour l'instant)** : aucune copie (règle
  de `CLAUDE.md`), ARKLIGHT reste un projet à part ; Cargo va chercher les crates dans la branche.
  En local, un `.cargo/config.toml` non versionné (`[patch]`) garde les chemins vers
  `..\ARKLIGHT PC` pour travailler sur les deux.
- **B. Crates dans le dépôt** (`crates/arklight-*`) : c'est la fusion complète (un seul
  programme, un seul dépôt) ; ARKLIGHT n'évolue plus à part.
