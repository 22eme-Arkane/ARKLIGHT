# What's new in ARKLIGHT

<!-- One « ## X.Y.Z · YYYY-MM-DD » section per version, newest first. For EVERY new version:
     write the entry here AND in nouveautes_fr.md. -->

## 2.0.0 · 2026-12-08

**ARKLIGHT 2.0: ARKLIGHT becomes live video and lighting software built on a music-synced timeline, and all of ARKLIGHT 1.0 moves into its Simulator page. ARKLIGHT 1.0 stays installed alongside.**

- **Videos in any format.** Non-HAP videos play directly and are converted to Hap Q in the background; FFmpeg is included.
- **FilmCraft-style clips.** Transform, crop, blend, speed, reverse playback, thumbnails in the timeline, effects dropped onto a clip.
- **Keyframes.** The ◆ diamond next to an inspector setting adds a key at the playhead (opacity, position, scale, rotation, effects, cue intensity and colour); changing the setting afterwards adds or updates the key. Keys show as diamonds on the clips, with the opacity or intensity curve; drag them, and right-click to pick the interpolation (linear, smooth, ease in / out, hold). Alt+K, Alt+← / Alt+→.
- **Smaller window.** No more cut-off labels: buttons tighten, panel buttons keep only their icon, the Live dashboard and the simulator toolbar wrap onto several lines, the inspectors share the space.
- **Console and MIDI.** The console opens at the bottom of the Timeline and Live pages, like the simulator's (adjustable height). One fader per track, and everything can be MIDI-learned with a right-click: scenes, cells, tracks, faders, macros.
- **Blackout-style lighting.** Command line (“1 thru 4 @ 50 red”), groups, colour and position palettes, series patching, DMX monitor and address conflicts, profile editor, timed haze machine, macros.
- **Per-track sequencer.** One row per Live track: a step on puts the track at 100 %, a step off at 0 % (video and light); a switch per row; several patterns (A, B, C…). A new pattern plays straight away; the Live scenes that launch it are picked under its dashboard, and the grid shows ♪ and its name on those scenes. A new row has all its steps on: switch off the ones you want. A new project starts with six scenes and pattern A.
- **Glitch effects.** A new category of 13 tempo-synced effects: slices, stretch, drip, blocks, aberration, VHS, liquid wave, shatter, digital snow, broken colours, echo, jitter, streaks. The Effects panel puts each category in a drop-down, and effects can also be dropped onto the video cells of the Live page.
- **Sequencer.** Effect lanes under each video track (“+ Effect”): the effect applies to the clip on the lit steps. Dragging across the steps switches several on or off at once. “Resync” button (Live and Sequencer, Shift+T): press on the “1” of the music and the first step lands on it again.
- **Clearer Live page.** Video thumbnails in the cells, a dashboard on a single line when there is room, a left-aligned grid with a zoom (− / +, Ctrl + wheel) for the overview, six scenes to start with, up to 16 video tracks, console faders you can drag, an inspector that scrolls with the wheel. Autopilot: “Start” / “Stop”.
- **Media.** “Details” view of the media pool: format, size, frame rate, duration, file size, status and folder in columns.
- **Live grid.** At the end of each layer, a “+” slot: drop a media file or a fixture on it to create a new scene. After a track is deleted, the tracks are renumbered (V1, V2…).
- **AUDIO clock.** The BPM follows the detected tempo even when stopped; Settings show how sure the detection is.
- **Timeline / Live mode.** A switch in the timeline and in the Live dashboard: “Timeline” hands every track back to the timeline, “Live” relaunches the last scene played. “Keep the live” and “Clear” also handle what the playing cells have already played.
- **Dragged fixtures.** A fixture dragged from the library onto a light track or cell joins the show and the cue under it (created if needed); never onto a video track.
- **Smooth menus.** Right-click menus and drop-down lists open inside the window, in the theme's colours, without freezing playback or the monitors.
- **Resolume-style mapping.** Screens and surfaces, Input / Output tabs, precise settings. A new screen gets a surface the size of the video; surfaces and masks move with a drag; right-click menus everywhere (delete, duplicate, bring forward, send backward); rectangle, ellipse or drawn masks (click the first point to close, click an edge to add a point). **Facade**: a photo of the venue or a plugged-in webcam shows under the output; “Calibrate” puts its 4 corners on the projected test pattern, the “Wand” turns a window, door or panel into a surface in one click, and “Find elements” finds them all at once.
- **ARKLIGHT 1.0 in the Simulator.** Console faders you can drag, Library, Console and Inspector buttons with the same icons as the other pages. The library (fixtures, stands, grip, set) and Scene list, the inspector, the 3D view (move, rotate, snap, haze, exposure, look through the camera, F11 full screen), frames, rags and flags, the editable 2D plot (shapes, text, dimensions, volumes, aligned background image, Print / PDF with equipment list and patch), the channel-by-channel console, sACN input, copy / paste and re-addressing, sequences and shots with their thumbnails, the examples (File › Open an example), a hand-drawn plan read by the AI (photo, HEIC included), the MIDI controller (console presets, learning, faders, flash, colours) and the drawn AZERTY shortcut keyboard.
- **Light plot exports.** PDF, PNG, SVG, equipment list, patch, MVR; stage objects (risers, columns, mic stands, musicians…).
- **Astera front panels and remotes.** The chosen fixture's menu, as on the device; the address you set goes back to the patch.
- **AI assistant** (Ctrl+7). It programs the show in plain language with AIODOS, Ollama or your ARKLIGHT API key; every action can be undone; ORAKLE dictation.
- **Generate a loop.** A short video from PANDORA's video AI (paid: the cost is shown before sending).
- **Setlist.** Several songs on the same rig in one project; next / previous song with Ctrl+Alt+→ / ←.
- **TC clock.** The timeline follows a sound desk's MIDI timecode.
- **A single window.** Launching ARKLIGHT a second time hands the show to the window already open.
- **Quiet start.** No console window on launch; the video output window only opens when you ask for it (View › Video output, Ctrl+4).
- **Start, backup and quit.** ArkLight opens on the Projects page. A backup copy of the modified show is made every minute and offered at the next start if the software did not close properly. When quitting (menu, Ctrl+Q or the window's close button), a window asks whether to save, with a “Donate” button. A new version shows as a ⬆ button in the top bar and can be installed on quit.
- **Live.** The button of a playing slot becomes a “stop” square: it stops that track only. The selected slot has a thick white frame (black in the light theme), no longer confused with the green of “playing”. The inspector is now called “Settings”. The grid opens at 70 %. A slot can be dragged to another scene or track (Ctrl on release: copied; onto an occupied slot, the two swap; onto “+”: a new scene). An effect dropped onto a slot flashes to show it landed, and dragging shows an “FX” tag.
- **Clip settings.** Sliders no longer jump back when clicked: grab the round knob for fine control (Shift: finer still) or click the track to jump there. New “Scale” that keeps proportions.
- **Steady video speed with the AUDIO clock.** Following the sound no longer makes the video jump back and forth: small offsets are ignored, large ones caught up smoothly over two beats, and a tempo change must be confirmed before it is followed. Frames per second next to Play: the engine's, the main clip's (shown / expected), its speed and any jumps.
- **Preview before the projection.** A scene, a slot or a pattern plays in the Preview monitor without touching the output (right-click a slot, “Show in preview” on a scene, “Preview” in the Sequencer); “To output” above the preview launches it for real. Lighting is not previewed.
- **Sequencer.** Pattern library: nine ready-made ones (four on the floor, offbeat, ping-pong, chaser, half-time, breakbeat, strobe, build-up, glitch on the beat) and the ones you save there, for every show. 8-step patterns. Effects placed on a track's clips and slots appear under it with every step on: turning a step off mutes the effect on that step.
- **Mapping.** A drawn mask is finished with a right-click, Enter or Escape. Ctrl + click and Shift + click select several surfaces and masks, deleted in one go (Delete or right-click). Façade element detection is more reliable with a dim webcam (stretched contrast, smoothed noise, averaged frames, thin or duplicate areas dropped), with a “Detail” setting.

## 0.6.0 · 2026-11-30

**First test build: timeline, Live grid, mapping, advanced lighting and links with other software.**

- Musical timeline, step sequencer, Live grid, mapping, pixel mapping, 3D simulator.
- Ableton Link, MIDI clock, OSC, tablet, audio input.
