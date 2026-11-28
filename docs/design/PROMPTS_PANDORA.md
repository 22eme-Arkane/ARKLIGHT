# Prompts PANDORA (Studio image, fal.ai) — logo et icônes d'ARKLIGHT

Même méthode que pour Cortège : planches générées dans PANDORA, choix d'un style, puis
redessin en SVG (vectoriel, teinté par le thème clair / sombre) pour l'interface Slint.
Le programme gardera à terme le nom **ARKLIGHT** : le logo part de l'identité actuelle
d'ARKLIGHT (« A » blanc plié sur dégradé rose → orangé, `..\ARKLIGHT PC\assets\logo.png`).
Prompts en anglais : les modèles d'image le suivent mieux.

Résultats rangés dans `docs/design/pandora/`.

## 1. Planche de logos (application Windows)

```
A single presentation board showing 10 different app icon proposals for "ARKLIGHT", a professional Windows software for live shows that drives video projection, projection mapping and stage lighting (DMX lights) on a music timeline, in the spirit of DaVinci Resolve and Resolume.

Layout: a clean grid of 5 columns x 2 rows on a neutral dark charcoal background (#1f1f22), each icon the same size, evenly spaced, with a small number (1 to 10) under each icon. No other text on the board.

Each icon: square with rounded corners (desktop app icon, Windows 11 and macOS style), one bold central symbol kept inside the central 70% safe zone, flat vector style with at most one soft gradient, strong silhouette, high contrast, perfectly readable at 32 px and at 16 px in a taskbar, no fine details, no thin lines, no photorealism, no words.

Brand continuity: the current ARKLIGHT logo is a bold white letter "A" built from folded paper-like strips, one leg folded inward, on a warm gradient from hot pink (#f2387f) to soft orange (#f7a35c). Proposals 1 to 5 keep this folded "A" idea and evolve it; proposals 6 to 10 explore new directions.

The 10 concepts:
1. The folded white "A" with a thin light beam leaving its apex, pink to orange gradient background.
2. The folded "A" whose inner triangle becomes a glowing projector lens, dark charcoal background, pink to orange gradient letter.
3. The folded "A" drawn as a stage truss with two small spotlights at the top, deep violet to pink gradient background, white truss.
4. The folded "A" whose crossbar is a waveform / music timeline, warm orange background, white letter, pink waveform.
5. The folded "A" made of three stacked translucent layers (video, light, audio), charcoal background, layers in pink, orange and white.
6. A spotlight cone seen from the side, beam forming a triangle, with a small play triangle inside the beam, navy background, warm white beam.
7. A projected rectangle on a tilted surface (projection mapping) with light rays, black background, neon pink and orange.
8. A circular step sequencer of 16 dots around a central play button, charcoal background, orange active dots.
9. A stage seen from the front: two light beams crossing above a screen, deep blue background, pink and orange beams.
10. An abstract monogram "A" made of light rays converging to a point, gradient from magenta to orange, white rays.

Overall mood: professional, cinematic, energetic, reliable, modern, made for stage and show technicians. Avoid any real brand logo (no Resolve, no Resolume, no Adobe "A"), no cartoon style, no 3D chrome, no lens flares overload.
```

## 2. Planche d'icônes de l'interface

```
A clean UI icon sheet for "ARKLIGHT", a professional Windows software for live video and stage lighting on a music timeline, with a dark interface like DaVinci Resolve. Dark charcoal background (#1f1f22). One single consistent icon family, displayed in a neat grid of 6 columns x 5 rows, each icon centered in its own cell with generous spacing, the icon name written in small light grey sans-serif text under each icon.

Style for ALL icons: modern flat line icons, rounded stroke ends and rounded joins, uniform stroke weight (like 1.75 px at 24 px size), drawn on a 24x24 grid with 2 px padding, simple geometric shapes, no gradients, no shadows, no 3D, no photorealism, perfectly readable at 22 px. Icons are light grey-white (#e6e6e8) line art, with ONE accent color only where specified (orange #e8833a, blue #4f86d9 or teal #2f8a7c). Same visual weight and same corner radius everywhere, as if drawn by the same designer.

Icons, in this order:
Row 1 (bottom page bar):
1. "Media" — a folder with a small film frame inside
2. "Timeline" — three horizontal track bars of different lengths with a vertical playhead, playhead accent orange
3. "Live" — a 3x3 grid of rounded squares, one square filled accent orange (clip launcher)
4. "Sequencer" — a row of 8 small squares, some filled, like a 16-step sequencer
5. "Lighting" — a PAR can stage light on a yoke, with a short beam
6. "Mapping" — a quadrilateral surface with four corner handles and a projected grid

Row 2 (bottom page bar, continued):
7. "Simulator" — a cube stage with a small spotlight beam inside
8. "Outputs" — a video projector with a light cone
9. "Settings" — three horizontal sliders with round knobs
10. "Appearance" — a circle half sun, half moon
11. "Engine" — a small server box with a heartbeat line, heartbeat accent teal
12. "DMX network" — three nodes linked by lines (Art-Net / sACN)

Row 3 (transport):
13. "Play" — a rounded triangle
14. "Pause" — two rounded vertical bars
15. "Stop" — a rounded square
16. "Tap tempo" — a fingertip tapping with two small impact arcs
17. "BPM" — a metronome
18. "Blackout" — a light bulb with a diagonal slash

Row 4 (tracks):
19. "Video track" — a film strip, accent blue
20. "Light track" — a small spotlight with three rays, accent teal
21. "Audio track" — a waveform, grey
22. "Mute" — a speaker with a slash
23. "Solo" — a headphone
24. "Lock" — a padlock

Row 5 (media and editing):
25. "Optimized media" — a film frame with a lightning bolt
26. "Proxy media" — a small film frame inside a larger dashed frame
27. "Light cue" — a lighting cue marker: a flag on a vertical line with a small beam
28. "Video clip" — a rounded rectangle with a play triangle
29. "Undo" — a curved arrow to the left
30. "Fullscreen" — four corner brackets

Overall mood: professional, precise, calm, made for show technicians working in the dark. No brand logos, no cartoon style.
```

## 3. Bandeau / écran d'accueil (optionnel)

```
A wide 16:9 splash screen for "ARKLIGHT", professional live video and stage lighting software. Dark charcoal background (#1f1f22) with subtle volumetric stage light beams in hot pink (#f2387f) and soft orange (#f7a35c) crossing from the top corners, faint haze, a thin music timeline with waveform running along the bottom third. Large empty calm area in the center-left for the logo and title to be added later. No text, no letters, no people, no brand logos. Cinematic, elegant, minimal, high-end software look.
```
