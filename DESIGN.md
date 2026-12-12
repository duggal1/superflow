# Superflow design system

The authoritative spec for every pixel Superflow draws: the web UI in `web/`
(onboarding and workspace) and the native notch in
`src-tauri/native/Permissions.swift`. Values here are the values in code. If
you change one, change it here in the same edit. `web/style.css` holds the
tokens; the canvas modules hold their own palettes, listed below.

## 1. Principles

1. **One accent.** Blue 650 `#2563eb` is the only hue. Its ramp is used only in
   pixel art (field, bars, waveforms). Red appears only for failure.
2. **Pixel grid first.** Anything drawn (icons, logos, progress, waveforms,
   charts, the ASCII field, switch knobs, status dots) is made of whole square
   cells on integer device pixels. No anti-aliased strokes, blur, glow or
   gradient where a hard cell works.
3. **Depth is inner light.** Surfaces separate by neutral steps and inset
   shadows (`--in-*`), never borders, dividers or outer drop shadows.
4. **Measured, never fake.** Every number, bar and wave comes from real data:
   bytes on disk, microphone level, decoded audio, SQLite rows. Animation only
   eases toward a measured target. Empty states say "nothing yet"; they never
   show placeholder numbers.
5. **Motion confirms.** Motion says "this changed". It runs at display rate,
   stops when there is nothing to show, and is off under
   `prefers-reduced-motion`. Layout never moves because of motion.
6. **Native semantics under custom skins.** A custom control is a real
   `button`, `input[type=range]`, `role=switch`, `role=tab` or listbox
   underneath, with keyboard and screen-reader behaviour intact.

## 2. Color

| Token | Value | Use |
|---|---|---|
| `--canvas` | `#000000` | window ground |
| `--card` / `--n100` | `#0a0a0a` | raised slabs; recessed wells |
| `--n130` | `#050505` | deepest well (logo tiles) |
| `--n140` | `#141414` | controls, keycaps, open history entry |
| `--n150` | `#000000` | pressed / selected nav |
| `--float` | `#171717` | toast, picker, hover |
| `--cell-off` | `#161616` | unlit progress cells, step bar |
| `--ink` | `#f2f2f2` | primary text, logos, wink |
| `--ink-2` | `#8c8c8c` | secondary text |
| `--ink-3` | `#5c5c5c` | captions, unlit glyphs |
| `--blue` | `#2563eb` | primary action, progress, selection dots |
| `--blue-700` / `-800` | `#1d4ed8` / `#1e40af` | primary hover / press; completed steps |
| `--blue-500` / `-400` / `-300` | `#3b82f6` / `#60a5fa` / `#93c5fd` | pixel highlights, check glyphs, live text |
| `--navy` | `#071334` | identity field ground, sidebar |
| `--navy-2` | `#0b1e4d` | granted badge, "on" chips, playing button |
| `--danger-ink` | `#f87171` | failure text and dots |

Canvas palettes (not CSS tokens):

- ASCII field: ground `#071334`; flow tints `#13307c #1d4ed8 #2563eb #3b82f6 #60a5fa #93c5fd`; wink tints `#c7d7fe #e8eefc #f2f2f2 #ffffff`.
- Download bar: unlit `#161616`, lit `#2563eb`, glint `#3b82f6`, live head `#60a5fa` / `#93c5fd`, failure `#7f1d1d`.
- Waveforms: live meter ramp `#1d4ed8 → #93c5fd`, centre `#bfdbfe`; audio preview played `#2563eb`, unplayed `#3a3a3a`, empty `#1f1f1f`, hover column `#f2f2f2`.
- Week chart: lit `#2563eb` (today `#3b82f6`), unlit `#1a1a1a`.
- Notch: black body; ink `(0.95,0.95,0.95)`, blue-300 `(0.58,0.77,0.99)`, blue `(0.15,0.39,0.92)`, needs-you red `(0.97,0.44,0.44)`.

Dark only. `color-scheme: dark`; the Tauri window is fixed `theme: "Dark"`.

## 3. Type

- **Display:** Serif Vinci italic (`VinciLocal`, `assets/fonts/SerifVinci.otf`), letter-spacing −0.03em. Setup titles `clamp(42px, 5vw, 56px)` / 1.02; page titles 44px / 1; identity statement `clamp(38px, 4.2vw, 52px)` / 0.98.
- **Text:** Instrument Sans variable (`InstrumentLocal`), weight 450 (text), 400 (descriptions), 500 (labels). Base 16px, letter-spacing −0.01em, `tabular-nums` everywhere so counters never jitter.
- **Scale:** 44 metric · 16 body · 15 row title · 14 control · 13 detail · 12 caption · 11 week labels.
- **Labels:** 12px, weight 500, +0.08em, uppercase, `--ink-3` (`.group-label`).
- Glyphs of the shortcut are always `⌃ ⌥ Space` (with spaces) in text, keycaps in UI.

## 4. Space, size, radius

- Spacing steps: 2, 4, 6, 8, 10, 12, 14, 16, 20, 24, 32, 40. Gaps between stacked rows are 2px (lists) or 6px (cards in a step).
- Hit targets: 44px default, 40px row actions, 36px audio play, 32px small buttons, never below 28px.
- Radii: window 28 (`--r-window`), popover/well 20 (`--r-pop`), row 14 (`--r-row`), keycap 12 (`--r-key`), pill `--r-full`. Pixel elements (switch knob, dots, cells) are square: radius 0.
- Window: 1100×720, min 540×600. Setup shell `min(1120px)` × `min(680px)`; workspace `min(1320px)` × `min(760px)`. At ≤900px columns tighten; at ≤680px panels stack.

## 5. Pixel grid rules

- A "cell" is a square of `n` device pixels; every canvas sizes its backing store to `round(css × dpr)` and draws integer rects only.
- **Icons:** 9×9 bitmaps in `icons.js`, rendered as one SVG path with `shape-rendering: crispEdges` at 18px (2 CSS px per cell) or 14/27px. A test asserts each is 9 rows of 9 bits and unique.
- **ASCII field:** 6×8 CSS-pixel cells, glyphs are our own 5×7 bitmaps (`' .:-=+*#%@'`), backing store one canvas pixel per CSS pixel, upscaled `image-rendering: pixelated` (each glyph pixel is an exact 2×2 block on Retina). The canvas is sized to whole CSS pixels.
- **Progress bar:** 4px pitch / 3px cell (CSS), 3 rows main bar, 1 row per-model bar; fractional leading column uses ordered 4×4 Bayer dither, so the head never blurs.
- **Waveforms and chart:** 2px cells on a 3px pitch (CSS), centre-symmetric for audio, bottom-up for the week chart.
- **Logos:** 24×24 one-tone bitmaps (`assets/brand/*-px.png`, `--ink` on transparent) shown at 48px with `pixelated`. Regenerate with `python3 -I .proof/design/fetch_logos.py && python3 -I .proof/design/pixelate_logos.py`; originals and previews stay in `.proof/design/logos/`.
- **Brand mark:** `pixel-wink.svg`, ink on transparent, never recoloured, never on a chip. In the ASCII field it is re-sampled onto the cell grid from the same 16-unit bitmap. The app PNG and ICNS use the same mark at integer scale.

## 6. Materials

| Token | Value | Use |
|---|---|---|
| `--in-raise` | `inset 0 2px 8px #ffffff04, inset 0 -8px 16px #0000008c` | cards, history entries |
| `--in-inset` | `inset 0 4px 12px #000000e6, inset 0 -2px 8px #ffffff06` | wells: inputs, rows in a step, meter, summary |
| `--in-lift` | `inset 0 2px 6px #ffffff14, inset 0 -4px 10px #000000b3` | buttons, keycaps |
| `--in-blue` | `inset 0 2px 6px #93c5fd66, inset 0 -6px 14px #0b1e4db3` | primary button, "on" switch |
| `--in-press` | `inset 0 4px 12px #000000e6` | pressed, selected nav, recording |
| `--in-float` | `inset 0 2px 14px #ffffff06, inset 0 -10px 24px #00000073` | toast, picker |

Nested surfaces are darker than their parent. Nothing in flow is lighter than `--float`.

## 7. Motion

| Token | Value | Use |
|---|---|---|
| `--t-press` | 90ms | press scale 0.98 |
| `--t-hover` | 120ms | hover color |
| `--t-state` | 200ms | switch, chevron, badge colors |
| `--t-enter` | 320ms | step / page enter, live strip expand |
| `--ease-out` | `cubic-bezier(.16,1,.3,1)` | everything entering |
| `--ease-in` | `cubic-bezier(.4,0,1,1)` | step exit (140ms) |

- **Step change:** old step fades and moves 8px out (140ms ease-in); new step fades and rises 12px in (320ms ease-out, 70ms delay). Both are absolutely positioned in a fixed stage, so the footer, progress bar and buttons do not move (tested: bounding boxes identical across all six steps and Back).
- **Permission granted:** the row's badge reveals left-to-right in 6 hard steps (260ms `steps(6)`), the row flashes navy once (520ms).
- **Download bar:** critically damped spring (ω = 11 s⁻¹) toward measured bytes, clamped to `[shown, measured]`: never ahead, never backwards. Ready state draws 100% at once.
- **Live meter:** attack τ 18ms, release τ 85ms, 11ms history shift, capped at 90 fps paint.
- **Audio preview:** playhead from `AudioContext.currentTime` each frame; loop runs only while playing.
- **ASCII field:** domain-warped value noise with travelling ribbons, ~0.6–0.9ms JS per frame at DPR 2; only changed cells are rewritten. Stops when the document is hidden or the window loses focus; under reduced motion draws one still frame.
- **Blink:** live status dots blink with `steps(2)` at 1s (no fades).
- **Notch:** see §10.
- Reduced motion: all CSS animation and transition durations become 1ms; canvases draw a single frame.

## 8. Components

- **Buttons:** pill, 44px. Primary = blue + `--in-blue`; secondary/ghost = `--n140` + `--in-lift`; small = 32px / 13px. Disabled 40% opacity, no shadow. Recording state = navy-2, pressed, blue-300 ink.
- **Pixel switch:** `button[role=switch]`, 44×24, radius 8; square 12px knob. Off: `#1c1c1c` track, `--ink-3` knob. On: blue track + `--in-blue`, white knob moved 20px.
- **Keycaps:** `kbd` ×3 (`⌃` `⌥` `Space`), 44px (64px large, 20px small), `--in-lift` + 3px hard bottom edge. Pressed (live `hotkey` event): drop 3px, blue-300 ink. Verified: navy-2 + `--in-blue`.
- **Permission row:** 64px well; pixel icon tile, name + reason, fixed 140px action slot so the swap from button to "Granted" badge never reflows.
- **Model card:** 48px logo tile on `--n130`, name, "maker · role · size", state at right ("Waiting", "%", check + "Verified", "Failed"), 1-row pixel bar under the copy.
- **Audio preview:** 36px play/pause (`aria-pressed`), pixel waveform with a transparent native range input on top (0–1000, `aria-valuetext` "0:03 of 0:11", arrow keys scrub, Space/Enter toggles), remaining time `-0:03` while playing. One preview plays at a time. Falls back to native `play_audio` only if bytes are unavailable.
- **History entry:** 48px row (time 64px · 6px outcome dot · one-line text · duration · chevron). Open: row text becomes the full date, detail shows transcript (selectable), audio preview, error line, actions (Copy, Show original, Recover when allowed), outcome chip, words · duration.
- **Outcome chip / dot:** blue = inserted, grey = saved / pasted unverified / imported, red = failed / interrupted.
- **Search:** pill well, pixel magnifier, clear button only when there is text, live match count ("31 matches", "40+ matches" when more pages exist).
- **Toast:** bottom-centre float pill, pixel glyph, 3.2s (critical 6s, red ink).
- **Scrubber / picker:** `controls.js`; range input under a 5px-pitch pixel track; listbox menu.

## 9. Screens

### Setup (6 steps)
Left: identity panel, navy ASCII field with the pixel wink, label "On-device dictation", statement "Speak freely. Keep it here." (quiet zone keeps the field off the text). Right: `01 / 06` counter + six 4px step cells, a fixed stage, footer with status line, Back and the primary action.

1. **Welcome** "Speak. It types." Three lines with pixel glyphs.
2. **Permissions** Microphone, Accessibility, Input monitoring. Rows update from the native `permissions` event the moment macOS changes (Swift observers; a 250ms Input Monitoring check runs only while this step or Settings is visible, via `watch_permissions {fast}`). A 2s poll runs only while a grant is pending. Continue unlocks when all three are granted.
3. **Models** total bar + bytes, rate (after 1.2s), ETA; three cards (NVIDIA Nemotron 475 MB, Superwhisper S1 Mini 484 MB, Silero VAD 1.8 MB). Already installed shows 100% and "Verified" without animation.
4. **Shortcut** large keycaps react to the real key state; "Test shortcut" arms verification; Hands-free switch.
5. **Practice** live meter and transcript well; Start/Stop in the footer.
6. **Ready** keycaps and a four-row summary (each row checked or flagged).

### Workspace
Sidebar (216px, navy): wink + name, nav (Dashboard, History, Settings; selected = pressed black with a 4px blue cell), a quiet ASCII field, footer with state dot, keycaps and current mode. Hidden field at ≤680px.

- **Dashboard:** Today (words, dictations · audio time, all-time totals) beside a 7-day pixel chart (words per local day). Live strip: one line when idle ("Ready to dictate" + mode hint); expands to meter and partial transcript while recording. Latest dictation: text, audio preview, Copy, Show in history, outcome, words · duration. Recent: next five rows, each opens History at that entry. All values from `overview` + `history`; empty store shows zeros and "Nothing dictated yet".
- **History:** title + "N dictations · N words", search (⌘F focuses), day groups (Today, Yesterday, weekday date) with words per day, 40 rows per page, next page loads when the end scrolls into view (Load older button as fallback), "End of history" note. Keyboard: ↑/↓/Home/End move, Enter toggles, Esc closes, ⌘C copies the focused entry. Imported rows have no audio and show no duration.
- **Settings:** tabs General (permissions, Dictation: shortcut + Hands-free, Sound), Engine (models, Superflow 2 import), Dictionary (add/remove spellings).

## 10. Notch (native)

`NotchView` in `Permissions.swift`, driven by `native::notch(seq, phase, level)` and `superflow_notch_mode(mode)`.

- Shape: black body merging into the hardware notch (square top, 10pt bottom radius) or a capsule on Macs without one. Each wing is 96pt; the panel frame is fixed (notch gap + 2×96 + 48), so opening never moves the window.
- Open/close: spring (response 0.30s, damping 0.86) on openness; content fades in after 55% open. Frame clock: `NSView.displayLink` on macOS 14+, 60 Hz common-mode timer on 13; the loop stops when closed and idle.
- Left wing: mode glyph + label, cross-faded over 160ms. Recording: "Hold to talk" (hold), "Hands-free" (latched), else "Listening". Then "Processing", "Saved", "Needs you" (red), "Starting", "No speech", "N words".
- Right wing: 7-column pixel wave while recording (level attack τ 28ms, release τ 140ms, history shifts every 45ms, cosine taper), a 3-cell stepper while processing, a state glyph otherwise.
- Terminal phases hide after 2.4s ("Needs you" and milestones after 5s).

## 11. Hands-free

- Hold ⌃ ⌥ Space stays the default: press starts, release stops.
- With Hands-free on (Settings or the Shortcut step; stored as `hands_free` in SQLite): a tap shorter than 300ms waits 400ms for a second press; a second press inside the window latches, and the next single press stops. A lone tap stops when the window lapses. Long holds never latch.
- The state machine is a pure function (`native::Hotkey::step`) with unit tests; the mode shows in the notch, the sidebar footer and the dashboard live strip via the `hotkey` event.
- Esc cancels a latched session, clears the live transcript and closes the notch. No text is inserted or saved to History. Hold-to-talk ignores Esc.

## 12. Proof

- `node tests/onboarding.mjs` (set `PLAYWRIGHT_PATH` if `playwright` is not resolvable) runs headless Chromium with an IPC double for every command and event, asserts behaviour, writes screenshots and frame timing to `.proof/design/shots/` (`report.json`). Frame targets: p95 ≤ 17.5ms, zero dropped frames over 5s for the ASCII field, download bar, practice meter and audio playhead.
- The IPC double proves the frontend contract only. Native claims (permissions push, notch, hotkey) need the real app.
