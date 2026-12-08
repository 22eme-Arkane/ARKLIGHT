# ARKLIGHT user charter

*Version 3, 8 December 2026 (ARKLIGHT 2.0)*

ARKLIGHT is free software for playing a show's video and lighting live, built on a timeline
locked to the music, with a live grid, a step sequencer, video mapping and a 3D lighting
simulator to prepare everything without any equipment. ARKLIGHT 2.0 brings together ARKLIGHT
LIVE and ARKLIGHT 1.0. This charter sets out the spirit in which we use it. It goes with the
terms of use.

## 1. The spirit of ARKLIGHT

- **The show comes first.** ARKLIGHT is designed not to stop during a show: the engine keeps
  playing even if the interface closes. It still has to be prepared and tested before every
  date.
- **Learn with confidence.** The simulator is a training ground: you can try anything, make
  mistakes and start again, with no risk to equipment or to anyone.
- **Your work belongs to you.** Your shows, media, lighting plots and settings stay on your
  computer. There is no account and no subscription.
- **Free and transparent.** The code is open (Apache-2.0 license): anyone can read it, check
  it and improve it.

## 2. The audience comes first

- **Strobes and flashes.** Fast effects (strobe, flash, chases, video strobe) can trigger
  seizures in photosensitive people. Warn the audience when the show contains them, and follow
  the venue's rules.
- **Powerful light and video.** Do not point a fixture, a laser or a video projector into the
  eyes of the audience or the performers.
- **Haze.** Hazers are operated with the venue's precautions (smoke detectors, ventilation,
  sensitive people).

## 3. On a real stage

- **A simulator is still a simulator.** The menus, colors, power figures and photometry of
  the simulator are reproductions, sometimes approximate. When in doubt, the manufacturer's
  manual and the crew's instructions prevail.
- **Safety cannot be programmed.** Rigging, stand loads, slings, electrical cabling, heat from
  the sources: ARKLIGHT drives the equipment and gives guidance, it does not validate its
  installation. Follow the safety rules and the people in charge of them.
- **Addresses and patch** prepared in ARKLIGHT are checked on the real equipment before the
  performance or the shoot.

## 4. The network

- ARKLIGHT sends Art-Net on the local network. **Do not connect it to the network of a show
  or a shoot in progress** without the agreement of the person in charge: it could take
  control of fixtures that are not yours.
- The tablet page and the OSC input accept commands from any device on the same network,
  without a password. Use a network of your own (or turn them off) when other people are
  connected to it.
- Ableton Link, the OSC output and the Art-Net and sACN inputs only exchange with other
  people's software if you have set them up: agree with them on who leads the tempo and the
  universes.

## 5. The microphone and sound

- The audio input only listens if you turn it on. The sound is analyzed on your computer
  (levels, tempo, hits); nothing is recorded or sent.
- The microphone can hear conversations around the computer: turn the audio input off when
  you do not need it. Dictation goes through ORAKLE, ARKANE's dictation app: your voice stays
  on your computer.

## 6. The AI assistant and generated loops

- The assistant uses **AIODOS**, ARKANE's local AI, or **Ollama** by default: your requests,
  the state of your show and attached photos are processed on your computer. ARKLIGHT only
  connects to AIODOS after you agree to it in AIODOS, and access can be withdrawn with one
  click. AIODOS is separate software, with its own charter.
- You can also choose an online service with your own key: its terms then apply to what you
  send it.
- The assistant acts on your behalf in your show: what you ask it to do is your
  responsibility, just like what you do yourself. Its answers can be wrong: check the result.
- "Generate a loop" uses a **paid** online service, with your own key: the cost is shown, and
  nothing is sent until you click "Generate (paid)". Respect that service's terms and other
  people's rights in what you ask of it.

## 7. Brands and manufacturers

- The names of fixtures, devices, software and formats (Astera, ARRI, Aputure, Ableton,
  Resolume, HAP…) belong to their owners. ARKLIGHT is neither affiliated with nor endorsed by
  them.
- You agree not to present ARKLIGHT, its screenshots or its shows as an official product,
  tool or document of a manufacturer.

## 8. Respect for others

- The clips, music, photos and fonts you use must be yours, free, or used with their authors'
  agreement.
- Share your shows freely, but respect other people's work: a show, mapping, patch or
  lighting plot prepared by someone else (including the photo of a paper plan used as a
  background) is only shared with their agreement.

## 9. Reporting

A bug, a wrong profile, a mistake in a menu or a security flaw is reported to the project
team, on its repository: github.com/22eme-Arkane/ARKLIGHT.
