# Nouveautés d'ARKLIGHT

<!-- Une section « ## X.Y.Z · AAAA-MM-JJ » par version, la plus récente en tête. À CHAQUE
     nouvelle version : écrire l'entrée ici ET dans whats_new_en.md. -->

## 2.0.0 · 2026-12-08

**ARKLIGHT 2.0 : ARKLIGHT devient un logiciel de live vidéo et lumière sur une timeline calée sur la musique, et tout ARKLIGHT 1.0 entre dans sa page Simulateur. ARKLIGHT 1.0 reste installé à côté.**

- **Vidéos de tous formats.** Les vidéos qui ne sont pas en HAP se lisent directement et se convertissent en Hap Q en tâche de fond ; FFmpeg est fourni.
- **Clips façon FilmCraft.** Transformation, cadrage, fusion, vitesse, lecture à l'envers, vignettes dans la timeline, effets glissés sur un clip.
- **Keyframes.** Le losange ◆ à côté d'un réglage de l'inspecteur pose une clé à la tête de lecture (opacité, position, échelle, rotation, effets, intensité et couleur des cues) ; changer ensuite le réglage pose ou met à jour la clé. Les clés se voient en losanges sur les clips, avec la courbe de l'opacité ou de l'intensité ; on les glisse, et le clic droit choisit l'interpolation (linéaire, douce, entrée / sortie douce, maintien). Alt+K, Alt+← / Alt+→.
- **Fenêtre réduite.** Plus de textes coupés : les boutons se resserrent, ceux des panneaux ne gardent que leur icône, le tableau de bord du Live et la barre du simulateur passent sur plusieurs lignes, les inspecteurs se partagent la place.
- **Console et MIDI.** La console s'ouvre en bas de la Timeline et du Live, comme celle du simulateur (hauteur réglable). Un fader par piste, et tout s'apprend en MIDI par clic droit : scènes, cases, pistes, faders, macros.
- **Lumière façon Blackout.** Ligne de commande (« 1 thru 4 @ 50 rouge »), groupes, palettes de couleur et de position, patch en série, moniteur DMX et conflits d'adresses, éditeur de profils, machine à brouillard à minuterie, macros.
- **Séquenceur par piste.** Une ligne par piste du Live : un pas allumé met la piste à 100 %, un pas éteint à 0 % (vidéo et lumière) ; interrupteur par ligne ; plusieurs patterns (A, B, C…). Un nouveau pattern joue aussitôt ; les scènes du Live qui le lancent se choisissent sous son tableau de bord, et la grille affiche ♪ et son nom sur ces scènes. Une ligne neuve a tous ses pas allumés : on éteint ceux qu'on veut. Un nouveau projet commence avec six scènes et le pattern A.
- **Effets Glitch.** Une nouvelle catégorie de 13 effets calés sur le tempo : tranches, étirement, coulure, blocs, aberration, VHS, onde liquide, éclats, neige numérique, couleurs cassées, écho, saccade, traînées. Le panneau Effets range chaque catégorie dans un menu déroulant, et les effets se glissent aussi sur les cases vidéo du Live.
- **Séquenceur.** Lignes d'effet sous chaque piste vidéo (« + Effet ») : l'effet s'applique au clip sur les pas allumés. Un glisser sur les pas en allume ou en éteint plusieurs d'un coup. Bouton « Recaler » (Live et Séquenceur, Maj+T) : on appuie sur le « 1 » de la musique et le premier pas retombe dessus.
- **Live plus clair.** Vignettes des vidéos dans les cases, tableau de bord sur une seule ligne quand la place suffit, grille à gauche avec un zoom (− / +, Ctrl + molette) pour la vue d'ensemble, six scènes au départ, jusqu'à 16 pistes vidéo, faders de la console qui se glissent, inspecteur qui défile à la molette. Pilote auto : « Lancer » / « Arrêter ».
- **Médias.** Vue « Détails » du chutier : format, taille, images/s, durée, poids, état et dossier en colonnes.
- **Grille Live.** Au bout de chaque couche, une case « + » : un média ou un projecteur lâché dessus crée une nouvelle scène. Après la suppression d'une piste, les pistes sont renumérotées (V1, V2…).
- **Horloge AUDIO.** Le BPM suit le tempo détecté aussi à l'arrêt ; les Réglages montrent l'assurance de la détection.
- **Mode Timeline / Live.** Un bouton dans la timeline et dans le tableau de bord du Live : « Timeline » rend toutes les pistes à la timeline, « Live » relance la dernière scène jouée. « Garder le live » et « Effacer » traitent aussi la partie déjà jouée des cases en cours.
- **Projecteurs glissés.** Un projecteur de la bibliothèque glissé sur une piste ou une case lumière entre dans le show et dans la cue visée (créée si besoin) ; jamais sur une piste vidéo.
- **Menus fluides.** Les clics droits et les listes déroulantes s'ouvrent dans la fenêtre, aux couleurs du thème, sans figer la lecture ni les moniteurs.
- **Mapping façon Resolume.** Écrans et surfaces, onglets Entrée / Sortie, réglages précis. Un nouvel écran a une surface à la taille de la vidéo ; les surfaces et les masques se déplacent d'un glisser ; clics droits partout (supprimer, dupliquer, monter, descendre) ; masques rectangle, ellipse ou dessinés (clic sur le premier point pour fermer, clic sur un bord pour ajouter un point). **Façade** : une photo du lieu ou une webcam branchée s'affiche sous la sortie ; « Caler » pose ses 4 coins sur la mire projetée, la « Baguette » fait d'un clic une surface d'une fenêtre, d'une porte ou d'un panneau, et « Repérer les éléments » les trouve tous d'un coup.
- **ARKLIGHT 1.0 dans le Simulateur.** Faders de la console glissables, boutons Bibliothèque, Console et Inspecteur aux mêmes icônes que les autres pages. La bibliothèque (projecteurs, pieds, grip, décor) et la liste Scène, l'inspecteur, la vue 3D (déplacer, tourner, aimant, brume, exposition, voir par la caméra, plein écran F11), les cadres, toiles et drapeaux, le plan 2D éditable (formes, textes, cotes, volumes, image de fond calée, Imprimer / PDF avec liste du matériel et patch), la console canal par canal, l'entrée sACN, copier / coller et ré-adressage, les séquences et plans avec leurs vignettes, les exemples (Fichier › Ouvrir un exemple), un plan dessiné à la main lu par l'IA (photo, HEIC compris), le contrôleur MIDI (préréglages de consoles, apprentissage, faders, flash, couleurs) et le clavier AZERTY dessiné des raccourcis.
- **Exports du plan de feu.** PDF, PNG, SVG, liste du matériel, patch, MVR ; objets de scène (praticables, colonnes, pieds de micro, musiciens…).
- **Face avant et télécommandes Astera.** Le menu du projecteur choisi, comme sur l'appareil ; l'adresse réglée revient au patch.
- **Assistant IA** (Ctrl+7). Il programme le show en langage naturel avec AIODOS, Ollama ou ta clé API d'ARKLIGHT ; chaque action s'annule ; dictée par ORAKLE.
- **Ouverture, sauvegarde et sortie.** ArkLight s'ouvre sur la page Projets. Une copie de secours du show modifié est faite chaque minute et proposée au lancement suivant si le logiciel s'est mal fermé. En quittant (menu, Ctrl+Q ou la croix), une fenêtre demande s'il faut enregistrer, avec le bouton « Faire un don » (aussi ❤ dans la barre du haut et dans le menu Fichier). Une nouvelle version s'annonce par un bouton ⬆ dans la barre du haut, et peut s'installer en quittant.
- **Live.** Le bouton d'une case qui joue devient un carré « stop » : il arrête cette piste seule. La case choisie a un cadre blanc épais (noir en apparence claire), qu'on ne confond plus avec le vert de « joue ». L'inspecteur s'appelle maintenant « Réglages ». La grille s'ouvre à 70 %. Un effet lâché sur une case clignote pour montrer qu'il est posé, et le glisser montre une étiquette « FX ».
- **Réglages des clips.** Les tirettes ne sautent plus en arrière au clic : on attrape le bouton rond pour un réglage fin (Maj : plus fin encore) ou on clique sur la piste pour y aller directement. Nouvelle « Échelle » qui garde les proportions.
- **Vitesse des vidéos stable en horloge AUDIO.** Le calage sur le son ne fait plus sauter la vidéo en avant et en arrière : les petits écarts sont ignorés, les grands rattrapés en douceur sur deux temps, et un changement de tempo doit se confirmer avant d'être suivi. Images par seconde à côté de Lecture : celles du moteur, celles du clip principal (montrées / attendues), sa vitesse et ses sauts éventuels.
- **Aperçu avant la projection.** Une scène, une case ou un pattern se joue dans le moniteur Aperçu sans toucher à la sortie (clic droit sur une case, « Voir dans l'aperçu » sur une scène, « Aperçu » au Séquenceur) ; « Vers la sortie » au-dessus de l'aperçu le lance pour de vrai. La lumière n'est pas en aperçu.
- **Séquenceur.** Bibliothèque de patterns : neuf tout prêts (quatre temps, contretemps, ping-pong, chenillard, demi-temps, breakbeat, stroboscope, montée, glitch sur le temps) et ceux qu'on y enregistre, pour tous les shows. Patterns à 8 pas. Les effets posés sur les clips et les cases d'une piste apparaissent sous elle, tous les pas allumés : éteindre un pas coupe l'effet sur ce pas.
- **Mapping.** Ctrl + clic et Maj + clic choisissent plusieurs surfaces et masques, supprimés d'un coup (Suppr ou clic droit). Repérage des éléments de la façade plus sûr avec une webcam peu éclairée (contraste étiré, bruit adouci, images moyennées, zones trop fines ou en double écartées) et réglage « Finesse ».
- **Générer une loop.** Une courte vidéo par l'IA vidéo de PANDORA (payant : le coût est affiché avant l'envoi).
- **Setlist.** Plusieurs morceaux au même plateau dans un projet ; morceau suivant / précédent par Ctrl+Alt+→ / ←.
- **Horloge TC.** La timeline suit le MIDI timecode d'une régie son.
- **Une seule fenêtre.** Lancer ARKLIGHT une deuxième fois passe le show à la fenêtre déjà ouverte.
- **Lancement discret.** Plus de console à l'ouverture ; la fenêtre de sortie vidéo ne s'ouvre qu'à la demande (Affichage › Sortie vidéo, Ctrl+4).

## 0.6.0 · 2026-11-30

**Premier build d'essai : timeline, grille Live, mapping, lumière avancée et ouverture vers les autres logiciels.**

- Timeline musicale, séquenceur à pas, grille Live, mapping, pixel mapping, simulateur 3D.
- Ableton Link, MIDI clock, OSC, tablette, entrée audio.
