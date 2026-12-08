# Portage d'ARKLIGHT PC dans le simulateur d'ArkLight

Décision de Matthieu (03/12/2026) : **tout ARKLIGHT PC** (le simulateur de plateau, « hyper
poussé ») est repris **dans la page Simulateur** d'ArkLight, une seule interface. ArkLight
devient ARKLIGHT 2.0 : le live vidéo et lumière **et** le simulateur complet. Après le portage :
installeur 2.0.0 « ArkLight », poussée sur GitHub, site de 22eme ARKANE.

Source : `..\ARKLIGHT PC\rust\crates\arklight-desktop` (branche `ancienne-version`), ~11 300
lignes de Rust et ~10 400 lignes de Slint. Les crates (`arklight-core`, `-render`, `-plot`,
`-onboard`, `-ai`, `-net`, `-midi`) sont déjà utilisées ; c'est l'**application** qui est portée.
ARKLIGHT 1.0 n'est pas modifié : son code d'interface est repris (même auteur, Apache-2.0) et
adapté à ArkLight, au thème PANDORA et à la navigation d'ArkLight.

## Architecture

- **La scène dans le show.** `Show::stage` garde un **projet ARKLIGHT** (`arklight_core::project::Project`
  en JSON) : placement 3D et réglages physiques des projecteurs (support, hauteur, accessoires,
  gélatines, état simulé), objets, grip, ambiance, plan 2D (formes, cotes, image de fond,
  cartouche), séquences et plans. Le protocole le garde en `serde_json::Value` (le moteur n'en a
  pas besoin).
- **Le patch reste la vérité du DMX.** `Show::fixtures` (adresses, univers, modes) pilote le
  moteur ; les projecteurs de la scène ont les mêmes identifiants. Ajouter un projecteur dans le
  simulateur l'ajoute au patch ; changer une adresse d'un côté la change de l'autre.
- **Édition comme dans ARKLIGHT.** L'interface reconstruit un `arklight_core::document::Document`
  sur la scène ; chaque geste est une `Edit` d'ARKLIGHT, rangée dans le show (une étape
  d'annulation d'ArkLight, envoyée au moteur comme toute modification).
- **Lumière.** En show, les projecteurs suivent le DMX du moteur d'ArkLight (comme aujourd'hui) ;
  en mode « console extérieure », ils suivent le DMX reçu d'une autre console (Art-Net / sACN),
  comme ARKLIGHT 1.0.
- **Migration.** Un show sans scène en reçoit une, construite depuis le patch, les objets et
  l'image de fond actuels (`simulator::show_changed`).

## Lots

| Lot | Contenu (ARKLIGHT PC) | État |
|---|---|---|
| S1 | Scène ARKLIGHT dans le show (`Show::stage`, `Document`), patch synchronisé, migration (`ui/src/stage.rs`) | ✅ |
| S2 | Bibliothèque complète (Lumières par marque / type / puissance, Pieds, Grip, Décor), recherche, glisser dans la vue ; liste Scène (groupes, projecteurs, objets, recherche, tri) — `ui/src/sim_panels.rs`, `ui/slint/sim_left.slint` ; un projecteur ajouté entre au patch à l'adresse libre suivante | ✅ |
| S3 | Inspecteur du simulateur : nom, dupliquer, supprimer, face avant, position et support, hauteur, accessoires, zoom, gélatines (nuancier), état simulé, patch — `ui/src/sim_inspector.rs` (repris d'ARKLIGHT), `ui/slint/sim_inspector.slint` ; Viser, Poser au sol, Cadrer, adressage à la suite, numéros Fix, CRMX ; la face avant ouvre celle de la page Lumière | ✅ |
| S4 | Vue 3D : poignées déplacer / pivoter, aimant 10 cm / 5°, cadrer, vues, voir par la caméra, surbrillance, affichage (faisceaux, halo, noms, adresses, Fix, grille, i/s), ambiance (sol, cyclo, clip, brume, exposition), plein écran | ✅ outils Déplacer / Tourner / Aimant, Vue…, Affichage… (sol, cyclo, pieds, surbrillance, halo, faisceaux, noms, Fix et adresses), barre d'ambiance, i/s, plein écran F11 (`simulator.rs`, `SimView` de `sim_left.slint`)  |
| S5 | Grip et lumière physique : cadres 6×6 à 20×20 et leurs toiles, drapeaux, réflecteurs, sacs de sable, pieds, poser au sol ; personnages, caméra, véhicules, mobilier | ✅ bibliothèque Grip / Pieds / Décor (S2), toiles, pieds, sacs et liste du matériel dans l'inspecteur (S3), lumière à travers les toiles par `arklight-render` ; « Voir par la caméra » (menu Vue…, touche C, clic droit sur la caméra, cadre 16/9 selon le capteur) |
| S6 | Plan 2D complet : outils de dessin (formes, textes, flèches, cotes), volumes en 3D, fond et cartouche, caler l'image de fond (deux points), affichage, « Imprimer / PDF » (plan + liste + patch) | ✅ éditeur de plan d'`arklight-plot` (`ui/src/plan2d.rs`, `ui/slint/sim_plan.slint`) : 9 outils, barre de l'élément (texte, couleur, rempli, pointillés, trait, hauteur 3D → volume dans la vue 3D, dupliquer, supprimer), « Affichage du plan… », « Fond et cartouche… » (couleur, image de fond importée / calée par deux points / au sol en 3D, production, chef électro), Échap / Suppr / Entrée, « Imprimer / PDF » (feuille HTML : plan, liste du matériel, patch) |
| S7 | Console canal par canal (projecteurs choisis, relâcher), DMX d'une console extérieure (Art-Net / sACN entrant, RDM), sélection : copier, coller, dupliquer, groupes, ré-adressage automatique | ✅ console d'ARKLIGHT sous la vue (`ui/src/sim_console.rs`, `ui/slint/sim_console.slint`) : familles par modèle et mode, faders canal par canal partant des trames du moteur, %, K, ° ou DMX, arc-en-ciel, relâcher ; actions moteur `set_console` / `release_console` écrites par `dmx.rs` après le programmeur ; entrée sACN fusionnée comme l'Art-Net (`network::sacn_in`, page Sorties) ; copier / couper / coller (Ctrl+C / X / V, 30 cm de décalage, adresses libres), « Adresses… » (conflits, sélection, tout à la suite, `sim_panels::readdress`). RDM pas porté : le répondeur d'ARKLIGHT fait passer le simulateur pour des projecteurs auprès d'une console, alors qu'ici le moteur pilote de vrais projecteurs — à revoir avec un vrai node |
| S8 | Séquences et plans, projets d'exemple (tournage de nuit, studio, clip), plan dessiné lu par l'IA (photo, HEIC), outils de l'assistant sur la scène | ✅ séquences et plans d'`arklight_core::plans` (`ui/src/sim_plans.rs`, `ui/slint/sim_plans.slint` : bouton du plan dans la barre, fenêtre « Séquences et plans… », vignettes prises sur la vue 3D) ; le plan ouvert est dans le patch, les autres attendent dans la scène (mêmes ids, groupes gardés) ; exemples tournage de nuit et clip d'ARKLIGHT (`shows/exemple-*.json`, Fichier › Ouvrir un exemple ; pas d'exemple « studio » dans ARKLIGHT) ; outils de scène d'`arklight-ai` dans l'assistant (aussi sur la page Simulateur), « Plan dessiné… » (photo tous formats, HEIC compris, `ui/src/picture.rs` repris d'ARKLIGHT) posée en image de fond et calée sur le dessin reconstruit |
| S9 | Commandes d'ARKLIGHT au MIDI, clavier AZERTY dessiné ; Bluetooth (fausse AsteraBox) quand ARKLIGHT l'aura fini | ✅ contrôleur d'`arklight-midi` sur la page Simulateur (`ui/src/sim_midi.rs`, `ui/slint/sim_midi.slint`, bouton « MIDI ») : préréglages des consoles (ADJ DMX Operator 384…), canal, apprentissage, assistants faders / groupes / projecteurs, enregistrer / exporter / importer un préréglage, fonctions choisies par ligne ; faders, flash, intensité et couleur passent par la console du simulateur (`sim_console::fader_unit`, `flash`, `set_intensity`, `set_color`), sélection, plans, ambiance, blackout, commandes du menu. Le moteur garde les entrées MIDI (Windows ne les ouvre qu'une fois) et relaie notes et CC (`watch_midi`, message `midi`). Clavier AZERTY dessiné d'ARKLIGHT dans Raccourcis clavier (`shortcuts::keyboard`, pavé numérique en plus) : touches prises et leur action, Ctrl / Alt / Maj, clic sur une touche = filtre. Pas essayé avec un vrai contrôleur MIDI (aucun branché ici). Bluetooth : attend ARKLIGHT |

Chaque lot : porté, essayé à l'écran, tests, commit. Rien n'est poussé avant la fin du portage.
