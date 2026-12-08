# ARKLIGHT terms of use

*Version 3, 8 December 2026 (ARKLIGHT 2.0)*

## 1. Purpose

These terms govern the use of ARKLIGHT, live video and lighting software and lighting
simulator for Windows, and of its updates. By installing or using ARKLIGHT, you accept these
terms and the user charter. If you do not accept them, do not install it, or uninstall it.

## 2. Publisher and license

ARKLIGHT is published by 22eme Arkane and the project's contributors. It is free software,
distributed under the Apache License, Version 2.0 (Apache-2.0, LICENSE.txt and NOTICE.txt
files installed with it). This license governs your rights over the code: using, studying,
modifying and redistributing it. These terms and the charter govern the use of the software;
they take away none of the rights the license gives you. Regarding the code, the license
prevails. FFmpeg, supplied with ARKLIGHT, keeps its own license (FFMPEG.txt file).

## 3. No account, no statistics

ARKLIGHT asks for no account or subscription, and sends no usage statistics. Your projects
are saved on your computer (by default in Documents\ARKLIGHT LIVE); it is up to you to back
them up, together with the media they use.

## 4. What ARKLIGHT contacts

- **GitHub**, at start-up, to find out whether a new version has been published, and, when you
  click "Download and install", to download that version's installer. Nothing else is sent.
- **Your local network**: it sends Art-Net (UDP port 6454) to the fixtures, serves the tablet
  page (TCP port 47811), listens for OSC (UDP port 8000) and, if you turn them on, Ableton Link
  (UDP port 20808), the OSC output and the Art-Net and sACN inputs (UDP port 5568).
- **Your MIDI controllers** connected to the computer.
- **Your computer's microphone or audio input**, only when you turn the audio input on: the
  sound is analyzed locally, never recorded or sent.
- For the AI assistant, **the service you choose**: AIODOS (offered by default) or Ollama,
  which run on your computer, or an online service (Anthropic, OpenAI, Mistral, Google) if you
  saved a key in ARKLIGHT 1.0. Your request, what the assistant reads from your show and the
  photos you attach are then sent to that service, under its own terms. ARKLIGHT reads these
  keys without ever writing or displaying them.
- For "Generate a loop", **fal.ai**, only when you click "Generate (paid)": your description and
  the video settings are sent there, and the generation is billed to you by that service, with
  your key.
- **winget**, the Windows installation tool, only when you click "Install FFmpeg": a console
  opens and shows you FFmpeg's license.
- **ORAKLE**, ARKANE's dictation app, when you click "Dictate": your voice stays on your
  computer.
- **Your computer itself**: the interface talks to the engine through a local port
  (127.0.0.1, port 47810, invisible from the network), and listens on another local port so
  that only one window opens.

## 5. A show tool, a simulator

ARKLIGHT drives real equipment: fixtures, hazers, video projectors, screens. You are
responsible for the settings, addresses and patch, for testing them before the show and for
the safety of the installation. Strobe effects can be dangerous for photosensitive people.

The simulator reproduces fixtures, menus, consoles and protocols from public documentation
and observation. These reproductions may be incomplete or wrong, and the values shown
(photometry, weight, power, stand loads) are indicative. ARKLIGHT does not replace training, a
manufacturer's manual or the safety rules of a stage or set.

## 6. Shows and content

- Your shows, mappings, lighting plots, settings and exports belong to you; the publisher
  claims no rights over them.
- The AI assistant's answers and actions may be wrong or unexpected: check the result. Every
  action of the assistant can be undone (Ctrl+Z).
- You alone are responsible for the media you use or generate (clips, loops, music, fonts,
  images), for what you import and for what you broadcast.

## 7. Trademarks

The trademarks and product names mentioned belong to their owners. They are mentioned only
to identify the equipment or software concerned; this implies no link with them.

## 8. Updates

ARKLIGHT tells you about newly published versions (Settings page); an update is never
installed during playback. You always choose whether to install. The "What's new" window
describes what changed in each version.

## 9. No warranty

ARKLIGHT is provided "as is", without warranty of any kind, as its license provides. Despite
the care taken, it may contain errors, lose data or stop. Test your show before every date
and keep backups.

## 10. Liability

To the extent permitted by law, the publisher and the contributors are not liable for damage
resulting from the use of ARKLIGHT or the inability to use it, in particular during a show,
on real equipment or on equipment set up or addressed from the simulator, nor for fees
charged by the online services you choose to use. These terms limit neither a liability the
law forbids limiting, nor the rights the law gives you as a consumer.

## 11. Stopping

You can stop using ARKLIGHT at any time by uninstalling it; your shows stay in their folder.

## 12. Changes

These terms and the charter may change. Each new version has a number and a date; the
installer shows it and asks you to accept it.

## 13. Governing law

These terms are governed by French law. In the event of a dispute, an amicable solution is
sought first; failing that, the French courts have jurisdiction, subject to the rules that
protect you in your country as a consumer. The French version of these texts prevails.

## 14. Contact

Questions, reports, security flaws: the project team, on its repository:
github.com/22eme-Arkane/ARKLIGHT.
