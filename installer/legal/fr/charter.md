# Charte d'utilisation d'ARKLIGHT

*Version 3, 8 décembre 2026 (ARKLIGHT 2.0)*

ARKLIGHT est un logiciel libre pour jouer en live la vidéo et la lumière d'un spectacle,
construites sur une timeline calée sur la musique, avec une grille live, un séquenceur, le
mapping vidéo et un simulateur 3D d'éclairage pour tout préparer sans matériel. ARKLIGHT 2.0
réunit ARKLIGHT LIVE et ARKLIGHT 1.0. Cette charte dit dans quel esprit on l'utilise. Elle va
avec les conditions d'utilisation.

## 1. L'esprit d'ARKLIGHT

- **Le show d'abord.** ARKLIGHT est conçu pour ne pas s'arrêter pendant un spectacle : le
  moteur continue de jouer même si l'interface se ferme. Il se prépare et s'essaie pour autant
  avant chaque date.
- **Apprendre en confiance.** Le simulateur est un terrain d'entraînement : on peut tout
  essayer, se tromper et recommencer, sans risque pour le matériel ni pour personne.
- **Ton travail t'appartient.** Tes shows, tes médias, tes plans de feu et tes réglages restent
  sur ton ordinateur. Il n'y a ni compte ni abonnement.
- **Libre et transparent.** Le code est ouvert (licence Apache-2.0) : chacun peut le lire, le
  vérifier et l'améliorer.

## 2. Le public d'abord

- **Stroboscopes et flashs.** Les effets rapides (strobe, flash, chenillards, stroboscope
  vidéo) peuvent déclencher des crises chez les personnes photosensibles. Préviens le public
  quand le spectacle en contient, et respecte les règles du lieu.
- **Lumière et vidéo puissantes.** Ne dirige pas un projecteur, un laser ou un vidéoprojecteur
  dans les yeux du public ou des artistes.
- **Brouillard.** Les machines à brouillard se pilotent avec les précautions du lieu
  (détecteurs de fumée, ventilation, personnes sensibles).

## 3. Sur un vrai plateau

- **Un simulateur reste un simulateur.** Les menus, les couleurs, les puissances et les
  photométries du simulateur sont des reproductions, parfois approchées. En cas de doute, la
  notice du fabricant et les consignes de l'équipe font foi.
- **La sécurité ne se programme pas.** Accroches, charges des pieds, élingues, câblage
  électrique, chaleur des sources : ARKLIGHT pilote le matériel et donne des repères, il ne
  valide pas son installation. On suit les règles de sécurité et les personnes qui en ont la
  charge.
- **Les adresses et le patch** préparés dans ARKLIGHT se vérifient sur le vrai matériel avant
  la représentation ou le tournage.

## 4. Le réseau

- ARKLIGHT envoie de l'Art-Net sur le réseau local. **Ne le branche pas sur le réseau d'un
  spectacle ou d'un tournage en cours** sans l'accord de son responsable : il pourrait prendre
  la main sur des projecteurs qui ne sont pas les tiens.
- La page tablette et l'entrée OSC acceptent les commandes de tout appareil du même réseau,
  sans mot de passe. Utilise un réseau à toi (ou désactive-les) quand d'autres personnes y
  sont connectées.
- Ableton Link, la sortie OSC et les entrées Art-Net et sACN échangent avec les logiciels des
  autres seulement si tu les as réglés : vérifie avec eux qui mène le tempo et les univers.

## 5. Le micro et le son

- L'entrée audio n'écoute que si tu l'actives. Le son est analysé sur ton ordinateur (niveaux,
  tempo, frappes) ; rien n'est enregistré ni envoyé.
- Le micro peut entendre les conversations autour de l'ordinateur : désactive l'entrée audio
  quand tu n'en as pas besoin. La dictée passe par ORAKLE, l'application de dictée d'ARKANE :
  la voix reste sur ton ordinateur.

## 6. L'assistant IA et les loops générées

- L'assistant utilise par défaut **AIODOS**, l'IA locale d'ARKANE, ou **Ollama** : tes
  demandes, l'état de ton show et les photos jointes sont calculés sur ton ordinateur.
  ARKLIGHT ne se connecte à AIODOS qu'après ton accord, donné dans AIODOS, et l'accès se
  retire d'un clic. AIODOS est un logiciel à part, avec sa propre charte.
- Tu peux aussi choisir un service en ligne avec ta propre clé : ses conditions s'appliquent
  alors à ce que tu lui envoies.
- L'assistant agit en ton nom dans ton show : ce que tu lui demandes engage ta
  responsabilité, comme ce que tu fais toi-même. Ses réponses peuvent être fausses : vérifie
  le résultat.
- « Générer une loop » passe par un service en ligne **payant**, avec ta propre clé : le coût
  est affiché, et rien ne part sans ton clic sur « Générer (payant) ». Respecte les conditions
  de ce service et les droits des autres dans ce que tu lui demandes.

## 7. Les marques et les fabricants

- Les noms des projecteurs, des appareils, des logiciels et des formats (Astera, ARRI,
  Aputure, Ableton, Resolume, HAP…) appartiennent à leurs propriétaires. ARKLIGHT n'est ni
  affilié à eux, ni approuvé par eux.
- Tu t'engages à ne pas présenter ARKLIGHT, ses captures ou ses shows comme un produit, un
  outil ou un document officiel d'un fabricant.

## 8. Le respect des autres

- Les clips, musiques, photos et polices que tu utilises doivent être à toi, libres, ou
  utilisés avec l'accord de leurs auteurs.
- Partage tes shows librement, mais respecte le travail des autres : un show, un mapping, un
  patch ou un plan de feu préparé par quelqu'un d'autre (y compris la photo d'un plan papier
  posée en fond) ne se diffuse qu'avec son accord.

## 9. Signaler

Un bogue, un profil faux, une erreur dans un menu ou une faille de sécurité se signale à
l'équipe du projet, sur son dépôt : github.com/22eme-Arkane/ARKLIGHT.
