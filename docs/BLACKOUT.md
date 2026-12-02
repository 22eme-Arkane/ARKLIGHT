# Méthodes de Blackout (playlist « Blackout App Tutorials ») → ArkLight

Source : la playlist YouTube donnée par Matthieu (47 vidéos, titres lus le 02/12/2026 ; les
vidéos elles-mêmes n'ont pas été regardées : ce qui suit vient de leurs titres ; les équivalences
et propositions sont à confirmer en les regardant).

## Ce que la playlist enseigne (regroupé)

| Thème Blackout | Vidéos | Équivalent dans ArkLight | À reprendre ? |
|---|---|---|---|
| Installation, connexion du matériel, CRMX / ART7 / Cerise | Setup, Hardware Connection, ART7 + Cerise | Art-Net (moteur) ; ART7 / AsteraBox côté ARKLIGHT (`arklight-ble`) | avec la fusion (volet Astera) |
| Syntaxe de commande (« 1 thru 4 @ 50 ») et syntaxe multicellule | Basic Syntax, Multicell Syntax | — | ✅ fait : ligne de commande de la page Lumière (« 2 thru 5 @ 80 rouge », groupes par leur nom, « tous », « effacer », « enregistrer » une cue à la tête de lecture) ; programmeur du moteur par-dessus le show |
| Patch, astuce décalage et écart | Patching, Patch Like a Pro : Offset & Gap | page Lumière (adresse ±1 / ±10) | ✅ fait : « Patch en série… » (nombre, écart ; à côté des canaux pris, numérotés à la suite) |
| Groupes, numérotation des groupes | Groupes, Group numbering | cues « Tous » ou une liste de projecteurs | ✅ fait : groupes de projecteurs (page Lumière), visés par les cues |
| Favoris (palettes de couleur, position…) | Favoris | palette de couleurs des cues | ✅ fait : palettes de couleur enregistrées (« + » dans l'inspecteur des cues) et palettes de position des lyres (page Lumière : pavé pan / tilt, « + », reprises par la ligne de commande : « Lyres public ») |
| Looks (états lumière), réordonner, retirer les effets | Looks, Reorder Looks, Remove Effects | cues de la timeline et cases du Live | en partie : un « look » = une cue ; réordonner = grille Live |
| Séquences (bonnes pratiques, multi-ensembles) | Sequences I et II | timeline, séquenceur à pas | — (déjà le cœur d'ArkLight) |
| Effets : aperçu, effets avancés I–III, chenillard « vortex » | Effects Overview, Advanced Effects, Vortex Chase | effets de cue (flash, pulse, strobe, chenillard, vague, aléatoire, décalage) | ✅ proposé : effets de position (cercle, huit) déjà partiels ; vortex = chenillard + décalage circulaire |
| Macros personnalisées, macro « stops » (niveaux en diaphragmes) | Custom Macros, Lighting in Stops | — | ✅ fait : macros (Console, colonne MACROS) : suite de commandes du MIDI learn avec attente en temps, lancées d'un bouton, en MIDI (clic droit) ou en OSC `/arklight/macro/N` |
| Faders : types, priorités, modes d'apprentissage, boutons | Fader Types, Fader Priorities, Fader Learn Modes, Fader Buttons | Console (faders de pistes, masters), MIDI learn de tout | ✅ fait en grande partie (Console, MIDI learn) ; à ajouter : fader « priorité » (HTP / LTP choisi par fader) |
| Encodeurs et Stream Deck | Encoders & Stream Deck mapping | MIDI, OSC, tablette | proposé : profil Stream Deck (par OSC / plugin) |
| OSC personnalisé, contrôle par OSC | Custom OSC command, Control with OSC | OSC entrant / sortant (`/arklight/…`) | ✅ déjà là |
| Entrée DMX | DMX Input | entrée Art-Net fusionnée HTP | ✅ déjà là |
| Timecode MIDI sur le réseau | Timecode a show with MIDI over network | MIDI clock, Link | ✅ fait : source d'horloge « TC » (MIDI timecode en quarts d'image : la timeline suit la régie, s'arrête avec elle) |
| Machine à brouillard liée aux looks | Link looks and automate hazer timings | — | ✅ fait : machine à brouillard (« + Brouillard », canaux débit / ventilateur) et effet de cue « Minuterie » (N mesures toutes les M mesures, calé sur la musique, décalable entre machines) |
| Niveaux très bas | Getting extremely low light levels | courbes 16 bits d'ARKLIGHT | à vérifier avec de vrais projecteurs |
| LivePlot (plan de feu pour toutes les consoles) | LivePlot walkthrough, 2 ways to select | « Plan 2D » du simulateur (ARKLIGHT) | ✅ fait : plan, choisir / déplacer, exports |
| Profils de projecteurs personnalisés, multicellule | Custom Fixture Profiles 1–2, Multicell | types définis dans le show (lyres, matrices) + bibliothèque d'ARKLIGHT | ✅ fait : éditeur de profils (page Lumière, « Profils ») : canaux dans l'ordre, valeur au repos, canaux de pixel, colonnes × lignes, course pan / tilt, patcher, dupliquer |
| Dépannage en 5 minutes | Troubleshooting | état DMX / vidéo dans la barre d'état | ✅ fait : moniteur DMX et conflits d'adresses (page Lumière) |

## Propositions, par ordre d'intérêt pour le live

1. Groupes de projecteurs et palettes (favoris) : programmer vite des cues sur « Face », « Contre »…
2. Patch en série avec décalage et écart.
3. Ligne de commande lumière (« 1 thru 4 @ 50 »), pour ceux qui viennent des consoles.
4. MIDI timecode en entrée (caler la timeline sur une régie son).
5. Moniteur DMX, éditeur de profils, macros, piste effets spéciaux. — Les cinq sont faits (02/12/2026) ; reste proposé : profil Stream Deck, fader « priorité » HTP / LTP.
