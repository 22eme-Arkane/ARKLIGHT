# Conditions d'utilisation d'ARKLIGHT

*Version 3, 8 décembre 2026 (ARKLIGHT 2.0)*

## 1. Objet

Ces conditions encadrent l'utilisation d'ARKLIGHT, logiciel de live vidéo et lumière et
simulateur d'éclairage pour Windows, et de ses mises à jour. En installant ou en utilisant
ARKLIGHT, tu acceptes ces conditions et la charte d'utilisation. Si tu ne les acceptes pas,
ne l'installe pas, ou désinstalle-le.

## 2. Éditeur et licence

ARKLIGHT est édité par 22eme Arkane et les contributeurs du projet. C'est un logiciel libre
et gratuit, distribué sous la licence Apache, version 2.0 (Apache-2.0, fichiers LICENSE.txt
et NOTICE.txt installés avec lui). Cette licence régit tes droits sur le code : l'utiliser,
l'étudier, le modifier, le redistribuer. Ces conditions et la charte encadrent l'usage du
logiciel ; elles ne retirent aucun des droits que la licence te donne. Pour ce qui touche au
code, la licence l'emporte. FFmpeg, fourni avec ARKLIGHT, garde sa propre licence (fichier
FFMPEG.txt).

## 3. Pas de compte, pas de statistiques

ARKLIGHT ne demande ni compte ni abonnement, et n'envoie aucune statistique d'utilisation.
Tes projets sont enregistrés sur ton ordinateur (par défaut dans Documents\ARKLIGHT LIVE) ;
c'est à toi d'en faire des sauvegardes, avec les médias qu'ils utilisent.

## 4. Ce qu'ARKLIGHT contacte

- **GitHub**, au démarrage, pour savoir si une nouvelle version est publiée, et, quand tu
  cliques sur « Télécharger et installer », pour télécharger l'installeur de cette version.
  Rien d'autre n'est envoyé.
- **Ton réseau local** : il envoie l'Art-Net (port UDP 6454) aux projecteurs, sert la page
  tablette (port TCP 47811), écoute l'OSC (port UDP 8000) et, si tu les actives, Ableton Link
  (port UDP 20808), la sortie OSC et les entrées Art-Net et sACN (port UDP 5568).
- **Tes contrôleurs MIDI** branchés à l'ordinateur.
- **Le micro ou l'entrée audio** de ton ordinateur, seulement quand tu actives l'entrée audio :
  le son est analysé sur place, jamais enregistré ni envoyé.
- Pour l'assistant IA, **le service que tu choisis** : AIODOS (proposé par défaut) ou Ollama,
  qui tournent sur ton ordinateur, ou un service en ligne (Anthropic, OpenAI, Mistral, Google)
  si tu as enregistré une clé dans ARKLIGHT 1.0. Ta demande, ce que l'assistant lit de ton
  show et les photos que tu joins partent alors chez ce service, selon ses propres conditions.
  ARKLIGHT lit ces clés sans jamais les écrire ni les afficher.
- Pour « Générer une loop », **fal.ai**, seulement quand tu cliques sur « Générer (payant) » :
  ta description et les réglages de la vidéo y partent, et la génération t'est facturée par
  ce service, avec ta clé.
- **winget**, l'outil d'installation de Windows, seulement quand tu cliques sur « Installer
  FFmpeg » : une console s'ouvre et te montre la licence de FFmpeg.
- **ORAKLE**, l'application de dictée d'ARKANE, quand tu cliques sur « Dicter » : la voix reste
  sur ton ordinateur.
- **Ton ordinateur lui-même** : l'interface parle au moteur par un port local (127.0.0.1,
  port 47810, invisible depuis le réseau), et écoute un autre port local pour n'ouvrir qu'une
  seule fenêtre.

## 5. Un outil de spectacle, un simulateur

ARKLIGHT pilote du vrai matériel : projecteurs, machines à brouillard, vidéoprojecteurs,
écrans. Tu es responsable des réglages, des adresses et du patch, de leur essai avant le
spectacle et de la sécurité de l'installation. Les effets stroboscopiques peuvent être
dangereux pour les personnes photosensibles.

Le simulateur reproduit des projecteurs, des menus, des consoles et des protocoles d'après
des documentations publiques et des observations. Ces reproductions peuvent être incomplètes
ou fausses, et les valeurs affichées (photométrie, poids, puissances, charges des pieds) sont
indicatives. ARKLIGHT ne remplace ni une formation, ni la notice d'un fabricant, ni les règles
de sécurité d'un plateau.

## 6. Les shows et les contenus

- Tes shows, mappings, plans de feu, réglages et exports t'appartiennent ; l'éditeur ne
  revendique aucun droit dessus.
- Les réponses et les actions de l'assistant IA peuvent être fausses ou inattendues : vérifie
  le résultat. Chaque action de l'assistant s'annule (Ctrl+Z).
- Tu es seul responsable des médias que tu utilises ou génères (clips, loops, musiques,
  polices, images), de ce que tu importes et de ce que tu diffuses.

## 7. Marques

Les marques et les noms de produits cités appartiennent à leurs propriétaires. Leur mention
sert seulement à désigner le matériel ou le logiciel concerné ; elle n'implique aucun lien
avec eux.

## 8. Mises à jour

ARKLIGHT te signale les nouvelles versions publiées (page Réglages) ; une mise à jour ne
s'installe jamais pendant la lecture. C'est toujours toi qui choisis d'installer. La fenêtre
« Nouveautés » décrit ce qui a changé dans chaque version.

## 9. Sans garantie

ARKLIGHT est fourni « en l'état », sans garantie d'aucune sorte, comme le prévoit sa licence.
Malgré le soin apporté, il peut contenir des erreurs, perdre des données ou s'arrêter. Essaie
ton show avant chaque date et garde des sauvegardes.

## 10. Responsabilité

Dans les limites permises par la loi, l'éditeur et les contributeurs ne sont pas
responsables des dommages qui résulteraient de l'utilisation d'ARKLIGHT ou de l'impossibilité
de l'utiliser, notamment pendant un spectacle, sur du matériel réel ou sur du matériel réglé
ou adressé d'après le simulateur, ni des frais facturés par les services en ligne que tu
choisis d'utiliser. Ces conditions ne limitent ni une responsabilité que la loi interdit de
limiter, ni les droits que la loi te donne si tu es consommateur.

## 11. Arrêter

Tu peux cesser d'utiliser ARKLIGHT à tout moment en le désinstallant ; tes shows restent dans
leur dossier.

## 12. Modifications

Ces conditions et la charte peuvent changer. Chaque nouvelle version porte un numéro et une
date ; l'installeur la montre et te demande de l'accepter.

## 13. Droit applicable

Ces conditions sont soumises au droit français. En cas de litige, une solution amiable est
cherchée d'abord ; à défaut, les tribunaux français sont compétents, sous réserve des règles
qui te protègent dans ton pays si tu es consommateur. La version française de ces textes fait
foi.

## 14. Contact

Questions, signalements, failles de sécurité : l'équipe du projet, sur son dépôt :
github.com/22eme-Arkane/ARKLIGHT.
