# Superflow — Design System

Dark-only, pixel-native interface for on-device dictation. This document supersedes the previous short spec: every value below is extracted from the shipped web code (`web/style.css` is canonical; `web/cursor-studio.html` and `web/diether.html` are self-contained experiments that reuse the token language with minor drift, flagged where relevant). Where the old spec and the code disagree, the code wins and the drift is listed in §13.

## 1. Philosophy

- **Restraint first.** One accent (Blue 650 `#2563eb`), one neutral ladder, no decorative color anywhere else. Recent work ("one restrained surface", "quiet picker") removed competing chrome; if a surface needs explanation, remove the surface.
- **Pixel precision over decoration.** Icons, cursors, the waveform, progress, and logos are built on integral pixel grids (9×9 icons, 5px scrubber pitch, physical-pixel waveform cells). Nothing is approximated with blur or gradients where a hard pixel cell will do.
- **Depth is inner light, never shadow or borders.** Separation comes from whitespace, 2px–8px gaps, neutral steps, and soft inset shadows. No borders, dividers, hairlines, or outer shadows in flow.
- **Motion is confirmation, not theatre.** Opacity-only entrances (220ms), a `scale(.98)` press, no bounce/spring/lift in the web UI. What moves is state; layout never moves.
- **Measured, never fake.** The waveform draws centre-out level history from the real microphone signal; downloading draws real bytes. Animation interpolates toward a measured target, then stops.
- **Native semantics under custom skins.** The scrubber is a real range input under a pixel track; the picker is a real listbox. Custom rendering never replaces keyboard/AT behaviour.

## 2. Visual identity & materials

- **Tone:** near-black neutral field, warm-neutral greys (`#0a0a0a`–`#171717`), one saturated blue used only for action, progress, identity shader, and the waveform.
- **Surfaces:** matte, opaque, flat fills. **No blur, no glass, no translucency/backdrop-filter anywhere in the product UI.** The only `filter` in the system is the picker's 220ms `blur(8px → 0)` entrance (§6). Canvas wells (`--n100` + `--in-inset`) sit inside raised slabs (`--card` + `--in-raise`); nested surfaces are always darker than their parent, and nothing in flow is lighter than `--float #171717`.
- **Identity field:** the onboarding left panel and the workspace sidebar are full-bleed pixel-shader fields (Blue 650 only) with content layered above at `z-index: 1` (panda mark, statements, nav). Fallback ground is `#050505`.
- **Brand mark:** the supplied pixel panda (`web/assets/brand/pixel-panda-on-dark.svg`, `#f2f2f2` on transparent; `pixel-panda.svg` is the `#050505` version), always `image-rendering: pixelated`, never recoloured, never given a background chip.
- **Window:** Tauri window is fixed dark (`theme: "Dark"`, `transparent: false`, `src-tauri/tauri.conf.json`), 1100×720, min 540×600 — the canvas stays `#000000` under every OS appearance. No light mode, no theme switch.

## 3. Colour system

Canonical tokens (`web/style.css :root`). Dark only; `color-scheme: dark` on `:root`, `html`, and `<meta name="color-scheme">`.

| Token | Value | Role / where used |
|---|---|---|
| `--canvas` | `#000000` | Page/window canvas; workspace `.page`; shader clear colour |
| `--card` | `#0a0a0a` | Raised panels: setup, hero, settings groups, history panes, download stage |
| `--n100` | `#0a0a0a` | Wells: fields, rows, chips, permission rows, meter/track grooves. Same value as `--card` — distinction is shadow, not fill |
| `--n130` | `#050505` | Hover step on `--n100` (history rows), active download row, identity/sidebar ground |
| `--n140` | `#141414` | Default resting fill of every secondary button, nav, permission action, settings tabs |
| `--n150` | `#000000` | Pressed/selected fill (buttons `:active`, nav current, tabs pressed, history current). Same value as `--canvas` |
| `--float` | `#171717` | Ceiling of the ladder: menus, picker trigger/menu, toast, button hover |
| `--float-hover` | `#101010` | Hover inside a menu; picker row hover |
| `--float-selected` | `#0a0a0a` | Selected picker row |
| `--ink` | `#f2f2f2` | Primary text and icons (`currentColor`) |
| `--ink-2` | `#8c8c8c` | Secondary text: meta, status, placeholders, readout, eyebrows |
| `--ink-3` | `#5c5c5c` | Defined for decorative/disabled text. **Currently unused** (`var()` count 0) |
| `--blue` | `#2563eb` | Blue 650. The only accent: primary buttons, progress, scrubber fill/thumb, shader accent, waveform ramp |
| `--success-surface` | `#15803d` | Granted-permission slab only (with `--in-success`, white label) |
| `--warning-surface` | `#c2410c` | **Defined, unused** — restricted/inconsistent states render neutral (see §8.2) |
| `--danger-surface` | `#b91c1c` | **Defined, unused** |
| `--danger-ink` | `#f87171` | Error text only: history detail error, critical toast. Never a fill |

Non-token colours in active use: primary hover `#1d4ed8`, primary active `#1e40af` (button-only literals); scrollbar `#2a2a2a`; focus ring `rgba(242,242,242,.24)`.

Waveform blues (`web/waveform.js`, blue-only ramp, louder = lighter): track `#0b1e4d`, ramp by depth `['#1d4ed8','#2563eb','#3b82f6','#60a5fa','#93c5fd']`, centre column `#bfdbfe`, peak markers `#dbeafe`.

Download blues (`web/download.js`) are computed, not tokens: the `--blue` channels scaled by `0.28…1.0` (`shadeBlue(factor)`), track `#050505`, throughput idle `#141414` on `#0a0a0a`.

## 4. Typography

Two bundled faces, `font-display: swap`, preloaded in `web/index.html`. No webfont service.

| Face | Source | Range | Used for |
|---|---|---|---|
| `VinciLocal` | `web/assets/fonts/SerifVinci.otf` (`format("opentype")`) | **italic only, weight 400** (`@font-face` declares `font-style: italic`) | Display statements/headings only. Fallback stack: `VinciLocal, Georgia, serif` |
| `InstrumentLocal` | `web/assets/fonts/InstrumentSans-Variable.woff2` | variable `400–700` | All UI and body text. Stack in product: `InstrumentLocal, sans-serif` |

Root defaults (`:root`): `font-size: 16px`, `font-weight: var(--w-text) = 450`, `letter-spacing: -0.01em`, `font-variant-numeric: tabular-nums`, `font-synthesis: none`, `text-rendering: optimizeLegibility`, antialiased (WebKit + grayscale Firefox).

Weight tokens: `--w-text: 450` (default UI), `--w-desc: 400` (descriptions/meta), `--w-strong: 500` (**defined, unused in main CSS**; the experiments use 500). Do not introduce 600/700 in product UI.

Scale (exact, from `web/style.css`):

| Style | Size | Weight | Antecedent |
|---|---|---|---|
| Identity statement | `clamp(38px, 4.2vw, 54px)`, lh `0.98`, ls `-0.03em`, italic | 400 | `.identity-statement` |
| Setup `h1` | `clamp(42px, 5vw, 58px)`, lh `1.02`, ls `-0.03em`, italic, `text-wrap: balance` | 400 | `.body h1` (also ≤680px: `clamp(40px, 11vw, 52px)`) |
| Page `h1` | `clamp(38px, 4vw, 48px)`, italic | 400 | `.page h1` |
| Hero `h2` | `clamp(28px, 3.2vw, 38px)`, lh `1`, ls `-0.03em`, italic | 400 | `.hero-copy h2` |
| History detail title | `30px`, lh `1.05`, ls `-0.025em`, italic | 400 | `.history-detail-title` |
| Figure (word count) | `clamp(40px, 5vw, 52px)`, lh `1.05`, ls `-0.03em` | 450 | `.figure` |
| Download title / page `h2` | `20px` / `18px`, lh `1.15`, ls `-0.02em` | 450 | `.download-stage-title`, `.page h2` |
| Body / intro / subtitle / practice / transcript | `16px`, lh `1.3` | 450 (body) / 400 (subtitle, intro) | `.body p`, `.setup-subtitle`, `.practice-output`, `.history-transcript` |
| Key cap (`⌃ ⌥ Space`) | `22px`, ls `0` | 450 | `.key` |
| Sound-control rows | `15px` | 450 | `.sound-control-row`, `.pixel-scrubber` |
| History item text | `15px`, lh `1.3` | 450 | `.history-item p` |
| Meta / status / detail / buttons-in-rows | `14px`, lh `1.3` | 400 (meta) / 450 (labels) | `.meta`, `#status`, `.permission-action` |
| Readout / scrubber output / detail meta | `13px`, tabular, right-aligned where numeric | 400 / 450 for the byte count | `.download-readout`, `.pixel-scrubber output` |
| Eyebrow / labels | `12px`, lh `1.2`, ls `0.02em` | 400 | `.identity-label`, `.eyebrow` |
| Model detail/status, history row meta | `12px`, lh `1.2` | 400 | `.download-model-detail`, `.history-row-meta` |

Rules: line-height never exceeds `1.3` in product UI; display type is always Vinci italic at 400 with negative tracking; changing numbers (bytes, %, counts) are always tabular.

## 5. Spacing, radii, elevation

**Spacing tokens lie dormant:** `--s1…s24` (4/8/12/16/24/32/48/96px) are declared in `:root` but have **zero `var()` uses** — all layout spacing in `web/style.css` is literal px. Treat the scale as the intended rhythm, not as live tokens. Structural values to copy: page padding `36px 40px 48px`; panel padding `32px`; card padding `24px`; row gap `8px`; section gap `28px`; button gap `10px`, inline padding `20px`; input padding `0 16px`; body outer padding `20px` (12px ≤680px).

**Radii:** `--r-full: 9999px` (all controls, inputs, toast, tabs), `--r-window: 28px` (panels, sidebar, page, hero, settings groups, download stage), `--r-pop: 20px` (menus, permission rows, practice output, meter, picker menu, history items). `--r-card: 40px` and `--r-inset: 28px` are **defined but unused** in main CSS. Literal radii in use: `14px` (picker rows, download model rows), `16px` (history rows), `10px` (download progress), `8px` (throughput). Keep nested radii concentric (outer 28 → inner 20 → row 14/16).

**Elevation = inner shadow only.** There are no outer shadows in flow. The ladder (`web/style.css`):

| Token | Value | Use |
|---|---|---|
| `--in-raise` | `inset 0 2px 8px #ffffff04, inset 0 -8px 16px #0000008c` | Raised panels (setup, hero, groups, panes, download stage) |
| `--in-lift` | `inset 0 2px 6px #ffffff14, inset 0 -4px 10px #000000b3` | **Default resting button/nav/tab** (the old spec's "primary black + `--in-action`" is superseded) |
| `--in-button` | `inset 0 4px 12px #000000e6, inset 0 -2px 8px #ffffff06` | Focus ring companion; identical value to `--in-inset` |
| `--in-inset` | same as `--in-button` | Wells: inputs, rows, tracks, progress segments |
| `--in-action` | `inset 0 2px 6px #ffffff12, inset 0 -5px 12px #ffffff08` | **Defined, unused in main UI** (used by Cursor Studio's primary) |
| `--in-float` | `inset 0 2px 14px #ffffff06, inset 0 -10px 24px #00000073` | Picker menu, toast |
| `--in-press` | `inset 0 4px 12px #000000e6` | `:active`, current nav/tab, selected states |
| `--in-blue` | `inset 0 2px 6px #93c5fd66, inset 0 -6px 14px #0b1e4db3` | Primary (blue) buttons |
| `--in-success` | `inset 0 2px 6px #86efac38, inset 0 -5px 12px #052e16b3` | Granted slab |
| `--in-warning` / `--in-danger` | `inset 0 2px 6px #fdba7438/#fca5a538, inset 0 -5px 12px #431407b3/#450a0ab3` | **Defined, unused** |

Progress segments use one-off `inset 0 2px 4px #93c5fd55, inset 0 -3px 5px #000000a6`. Disabled controls: `opacity: 0.4`, `box-shadow: none`, default cursor.

**Pixel pitch rules (load-bearing):**
- Scrubber fill: `repeating-linear-gradient(90deg, var(--blue) 0 3px, transparent 3px 5px)` — **3px pixel + 2px gap = 5px pitch**, 2px tall (`top/bottom: 21px` in a 44px track), inset 5px from each end. Thumb travel is calculated against the same 10px inset (`5px + amount × (100% − 10px)`) so the thumb centre never leaves the pixel field.
- Waveform: pitch `max(3, round(4 × scale))`, cell `max(2, round(2 × scale))`, `scale = min(devicePixelRatio, 2)` — pitch/cell scale together so the drawing is resolution-independent and never drifts (commit `b241fc9`).
- Download progress: cell `5 × ratio`; throughput: `4px` cell + `2px` gap. Shader: `PIXEL_SIZE = 3 × ratio` (`web/shader.js`).

**Layout shells:** onboarding `.shell` = `minmax(300px,.82fr) minmax(460px,1.18fr)`, `width: min(1120px,100%)`, `min-height: min(680px, 100dvh−40px)`; workspace = `208px minmax(0,1fr)`, `width: min(1320px,100%)`, `height: min(760px, 100dvh−40px)`, `min-height: 560px`. Breakpoints: `900px` (shell columns `minmax(220px,.72fr) minmax(400px,1.28fr)`, workspace sidebar 180px, hero stacks), `680px` (single column, identity collapses to a 176px header strip, sidebar becomes a 3-tab top bar, `shortcut-footer` hidden).

## 6. Motion

Easings: `--ease-out: cubic-bezier(0.16, 1, 0.3, 1)` everywhere; `--ease-in-out: cubic-bezier(0.65, 0, 0.35, 1)` is **defined but unused** in main CSS. The toast uses a one-off `cubic-bezier(.19,1,.22,1)`.

| Motion | Spec | Notes |
|---|---|---|
| Button state | `background-color/box-shadow/opacity 120ms ease-out`, `transform 160ms ease-out`; `:active` shortens to `90ms` + `scale(.98)` | Only transform in the system besides picker/toast |
| Page/step entrance | `content-arrive` / `page-arrive`: **opacity only**, `220ms ease-out`, both | No translate, no scale, no stagger |
| Picker menu | `picker-arrive 220ms`: `opacity 0→1`, `filter: blur(8px)→0`; chevron `rotate(180deg)` over `180ms` | Menu transform-origin `top center` |
| Toast | WAAPI `320ms cubic-bezier(.19,1,.22,1)`: `translate(-50%,8px) scale(.97) → translate(-50%,0) scale(1)`; auto-hide 4000ms (6000ms critical) | Skipped entirely under reduced motion |
| Download progress | Approaches target by `×0.22` per frame, paint capped at 90fps, snaps within `0.001`; leading glint column advances every 90ms | Reduced motion: snaps instantly |
| Waveform | Exponential smoothing: attack τ `18ms`, release τ `85ms`; trail shifts every `11ms`; paint capped `90fps`; pauses when hidden | Reduced motion: trail/peaks filled flat at current level, no shift |
| Identity shader | WebGL2, cap `90fps` (2D fallback `60fps`), `PIXEL_SIZE 3×ratio`, DPR cap 2; pauses when hidden or reduced-motion; context-loss → restore or 2D fallback | 7 discrete brightness levels: `0.40 + floor(energy×6)/6 × 0.58` × `--blue` |

Shader field (`web/shader.js`): diagonal sweep `exp(−d×18)` where `d` from `uv.x×0.56 + uv.y×0.72 − time×0.09`, plus value-noise field, sine bands, and per-pixel grain; energy clamped `0.04–0.78`. Contiguous square pixels, no gaps, `image-rendering: pixelated`.

**Deliberately not animated:** layout position/size, hover lift, bounce/spring (web), `transition: all` (used nowhere), scrolling (native), the panda mark. See §13 for the native Swift spring, which has no web equivalent.

Reduced motion is handled at every layer: CSS `@media (prefers-reduced-motion: reduce)` collapses all durations to `1ms !important` and removes enter animations; JS checks `matchMedia` in waveform, shader, download, diether, and the toast.

## 7. Iconography & cursors

**Product glyphs (`web/icons.js`).** One family, one grid: each glyph is a **9×9** string bitmap rendered to an **18×18** viewBox (each cell = 2×2 rect, merged into one `currentColor` path), `shape-rendering: crispEdges`, `aria-hidden="true"`, class `.pixel-icon` (`image-rendering: pixelated`). No stroke, no imported icon set, no decorative boxes. Glyphs: `Dashboard`, `History`, `Settings`, `microphone`, `accessibility`, `inputMonitoring`, `play`, `stop`, `mark`, `milestone`, `attention`, `complete`, `minus`, `close`, `processing`. Render sizes by context: nav `20px`, wordmark/record `18px`, identity mark `44px`, sound-preview/toast `16px` (preview icons in `--ink-2`). Unknown names throw.

**Brand/model marks:** panda as above. Download logos are source art rasterised to pixels at runtime (`web/download.js`): drawn to a 16×16 offscreen canvas (NVIDIA cropped to `x 10/24, y 4/24, w 14/24, h 16/24`; S1-mini inset 10%), alpha kept, S1 visibility `clamp((luminance−0.2)/0.28)`, then nearest-neighbour upscaled (`imageSmoothingEnabled: false`). Silero VAD has no asset — it draws five `#0a0a0a` pixel bars procedurally. Assets: `web/assets/brand/{nvidia.svg, s1-mini.webp, pixel-panda*.svg}`.

**Cursors (`web/cursors/*.svg`).** Four files, identical construction: `30×30` intrinsic, `viewBox 0 0 48 48`, single path, `fill:#fff`, `stroke:#000`, `stroke-width:2.2`, round caps/joins.

| File | Role | Hotspot in `web/style.css` |
|---|---|---|
| `arrow.svg` | Default on `body` | `url(...) 4 4, default` |
| `pointer.svg` | Buttons, range inputs | `4 4, pointer` |
| `grab.svg` | **Unused in main CSS** (reserved; used by Cursor Studio packs) | — |
| `grabbing.svg` | Scrubber while `:active` | `4 4, grabbing` |

Disabled controls use the native `default` keyword, never a pixel cursor. Text inputs use native `text` — a known exception to the pixel-cursor rule (§13). Diether uses the same files at hotspot `3 3`.

**Cursor Studio packs** (`web/cursor-studio.html`, experiment): 8 sets × 4 cursors = 32 (`Standard`, `Sketch-based`, `Pixelated`, `Novel`, `Bubblegum`, `Ink`, `Chrome`, `Porcelain`), inline 48×48 SVGs with per-pack hotspots; selecting a pack reapplies all four as CSS variables page-wide. Its own UI icons (copy/download/check) are stroke-based (`24` viewBox, `stroke-width 1.6`, round) — an experiment-local deviation from the pixel system.

## 8. Component inventory

### 8.1 Shells & onboarding (`web/index.html`, `web/onboarding.js`, `web/style.css`)

- **Identity panel** (`.onboarding-identity`): `#050505`, radius `28px 0 0 28px`, padding `32px`, shader canvas absolute behind; panda `56px`; eyebrow `ON-DEVICE DICTATION` (12px, `--ink`); statement in Vinci italic. ≤680px: radius all `28px`, min-height `176px`, logo `44px`, label `10px`, statement `24px`.
- **Setup panel** (`.setup`): `--card` + `--in-raise`, radius `0 28px 28px 0`, padding `32px 40px 24px`. Six steps (`Speak. It types.` / Permissions / Local models / Your shortcut / Try dictation / Ready to flow.), each re-rendered with `.enter` opacity animation and focus moved to the `h1` (`tabIndex=-1`).
- **Progress segments:** 6 pills, `height: 8px`, `flex: 1`, `--n100` + `--in-inset`; current/complete Blue 650 with the one-off inner shadow in §5. `aria-label="Setup progress"` on the container.
- **Permission rows** (`.permission`, min-height `56px`, `--n100` + `--in-inset`, radius `20px`, padding `8px 14px`): label + pixel icon (`microphone`/`accessibility`/`inputMonitoring`) left; right side is either an action pill (min-width `92px`, min-height `44px`, `--n140`+`--in-lift`, hover `--float`) or, when granted/restricted, a non-interactive `36px` status slab. **Granted** = `--success-surface #15803d` + `--in-success` + white text. Restricted, inconsistent, denied, notGranted all render **neutral** (`--n140`+`--in-lift`) with text labels `Granted/Restricted/Check settings/Settings/Grant`; the old orange/red slabs are not shipped. A single pending request disables all actions; notices appear as `.status-line` (14px `--ink-2`, `role=status`).
- **Shortcut key cap** (`.key`): full pill, min-height `56px`, `--n100` + `--in-inset`, `22px` `⌃  ⌥  Space`.
- **Practice output** (`.practice-output`): min-height `80px`, max `240px`, scroll, radius `20px`, `--n100` + `--in-inset`, `16px/1.3`, `aria-live=polite`.

### 8.2 Buttons, fields, tabs

- **Button (base):** inline-flex, min-height `44px`, gap `10px`, padding `0 20px`, radius full, `--n140` + `--in-lift`, weight 450, pixel pointer cursor. Hover `--float`; `:active` `--n150` + `--in-press` + `scale(.98)` (90ms); disabled `opacity .4`, no shadow, default cursor.
- **Primary:** `--blue` + `--in-blue`; hover `#1d4ed8`; active `#1e40af` + `--in-press`. Context sizes: setup footer `min-width 180px/min-height 50px`; record `168×48px`; model-download `160×44px`, inline padding `16px`. (Old spec said primary = pure black; that is now Cursor Studio's primary only.)
- **Inputs:** min-height `48px`, padding `0 16px`, radius full, `--n100` + `--in-inset`, placeholder `--ink-2` at opacity 1.
- **Settings tabs:** pill container `--card` + `--in-inset`, padding `4px`, gap `6px`; tabs `--n140`+`--in-lift`, pressed = `--n150`+`--in-press` (`aria-pressed`). Refocuses the active tab after re-render.

### 8.3 Workspace: sidebar, Dashboard hero, History, Settings (`web/onboarding.js` renderers)

- **Sidebar:** `#050505` (shader behind), radius `28px`, padding `24px 16px`, brand panda `40px`; nav buttons (48px, `--n140`+`--in-lift`, icon 20px `currentColor`, hover `--float`, current `--n150`+`--in-press` + `aria-current="page"`); footer `⌃ ⌥ Space` 14px `--ink-2`, hidden ≤680px.
- **Page:** `--canvas`, padding `36px 40px 48px`, native scroll (`thin`, `#2a2a2a` on transparent, `overscroll-behavior: contain`), children fade in with `page-arrive`.
- **Hero (Dashboard):** `--card` + `--in-raise`, radius `28px`, padding `32px`, grid `1fr minmax(240px,.68fr)`. Left: eyebrow `YOUR WORK, LOCALLY`, Vinci `Words, kept yours.`, 14px description. Right: figure (`clamp(40px,5vw,52px)`) + `Dictations` detail + time-saved (tabular). **Meter** spans full width, `height: 92px` (100px standalone), radius `20px`, `--n100` + `--in-inset`, `pixelated`; `role=img`, `aria-label="Microphone level"`. Below: live transcript (`.practice-output`, transparent/shadowless inside hero) and `.record-controls`: status line left, primary Record right (icon swaps `microphone`↔`stop`, label `Record here`/`Stop recording`/`Processing…`, disabled while processing or models not ready).
- **There is no floating recorder pill in the web UI.** Recording is in-page (hero meter + button). A native notch panel exists in `src-tauri/native/Permissions.swift` (`QuietPanel`: borderless, non-activating, clear background, no shadow, ignores mouse) and a SwiftUI mirror in `macos/` — see §12/§13.
- **History:** two panes (`minmax(220px,.72fr) / minmax(0,1.28fr)`, gap `16px`, both `--card`+`--in-raise` radius `28px`). List pane: search input (debounced 180ms), rows (radius `16px`, `--n100`+`--in-inset`, hover `--n130`, current `--n150`, active `--in-press`), 2-line clamped title 14px/450, meta 12px. Roving tabindex: selected row `0`, others `-1`; `↑/↓/Home/End` move **and** activate. Detail pane: Vinci 30px title, meta 13px, transcript well (`16px/1.3`, min-height `180px`), error in `--danger-ink`, actions (Copy / Show original / Play audio / Recover). Dashboard shows the first 3 as `.history-item` cards (radius `20px`, padding `18px 20px`) with an `.empty` state (`No dictations yet…`, 15px centred `--ink-2`). Load-more appears at 40-row pages.
- **Settings groups:** `--card` + `--in-raise`, radius `28px`, padding `24px`, gap `14px`; `h2` 16px. Tabs: General (Permissions, Sound, Shortcut) / Engine (engine row + Superflow 2 history import state) / Dictionary (two inputs + primary Add, rows with Remove; maxLength 128; `.field-row` collapses to one column ≤680px).

### 8.4 Sound controls: pixel scrubber + custom picker (`web/controls.js` + CSS)

- **Pixel scrubber** (`.pixel-scrubber`, grid `1fr minmax(180px,260px)`, gap `20px`, min-height `48px`, label `15px`): a real `<input type=range min0 max100 step1>` over a drawn track. Track `44px` tall, radius full; groove `::before inset 14px 0` (`--n100`+`--in-inset`); fill per §5 (`--amount` custom property drives `clip-path`); thumb `10×14px` at `top:15px`, notched pixel polygon (`20%/80%` steps), `--blue` with `inset 0 2px 4px #ffffff12, inset 0 -3px 4px #000000e6`; native input `opacity:0`, `touch-action: pan-y`, grab cursors. Output column `44px`, `13px` tabular `%`, right-aligned. Keyboard = native range (arrows ±1). Volume stepper adds `44px` `−`/`+` buttons (18px glyphs) at ±10. Behaviour: `input` event paints + live-updates audio volume; `change` commits one serialised save, reverting to the last saved value on error. Disabled scrubber: whole control `opacity .4`.
- **Custom picker** (`.custom-picker`): trigger is a full-width button, `--float` + `--in-inset`, 14px, left text (ellipsis) + pixel chevron (`10×6px`, `--ink-2`, clip-path chevron, rotates 180° in 180ms when open); hover `--float-hover` **unless expanded**. Menu: `position:fixed`, `z-index 20`, radius `20px`, `--float` + `--in-float`, padding `4px`, gap `2px`, `max-height: calc(100dvh − 16px)`, width `min(100vw−16, max(132, triggerWidth))`, placed 6px below (flips above near viewport bottom, clamped 8px). Rows: min-height `44px`, radius `14px`, transparent; hover/selected `--float-hover` + `--in-inset`; selected `--float-selected` + `8×8px` pixel-diamond `::after` in `--ink`. Semantics: `aria-haspopup=listbox`, `role=listbox/option`, `aria-selected`; opens focused on the selected option; `↑/↓/Home/End` cycle, `Esc`/`Tab` close and refocus trigger; outside `pointerdown`/`focusin`/scroll/resize closes.
- **Sound rows:** Interface sounds On/Off toggle (`aria-pressed`, min-width `88px`); Hover sound picker (`Classic`/`Mechanical`, persisted to `localStorage superflow.hoverCue`); previews — five pills (44px, 16px `play` icon in `--ink-2`) for Click/Select/Mechanical/Done/Needs you, disabled with a toast during recording.
- **Interface sound feedback** (`web/sound.js`): one bounded audio lane, priority hover(1) < click(2) < preview/done(3) < needs(4); hover plays at `0.25×` volume, sampled cues at `0.65×`; hover triggered by `pointerover` (mouse only, throttled **90ms**, suppressed while recording/processing); click sound = `select` in nav/tabs/`aria-pressed` contexts, else `classic`. Synth cues: classic = 800Hz sine, 15ms; select = 980+1470Hz, 45ms; mech = 510+1770Hz, 35ms. `done`/`needs` are WAV files (`web/sounds/`). Audio unlocks on first `pointerdown`.

### 8.5 Download experience (`web/download.js`)

Card (`.download-stage`: `--card`+`--in-raise`, radius `28px`, padding `24px`, gap `14px`) containing: eyebrow `ON-DEVICE MODELS` + `20px` title (changes per model: `NVIDIA Nemotron 3.5` / `S1-mini · Transcript cleanup` / `Silero · Voice activity` / `Verifying…` / `Models ready`) + 14px state line; NVIDIA brand pixel canvas `56×40px` right; **progress canvas** (height `20px`, radius `10px`, `--n100`+`--in-inset`, cell `5×ratio`): solid region at `0.82×` blue, one full-blue glint column stepping every 90ms, 5 leading columns ramped `0.28→1.0`, then an ordered-dither tip (Bayer 4×4, 5 bands — the one sanctioned dither outside experiments); **readout** 13px grid `1fr auto auto` tabular (bytes `0.0 MB of ~961 MB` in `--ink`/450, rate, remaining); **throughput canvas** (height `20px`, radius `8px`, 4 rows × `4px` cells + `2px` gaps, active `0.58×`/top row `1×` blue, idle `#141414`); **model rows** for Nemotron 3.5 / S1-mini / Silero VAD (min-height `40px`, grid `32px 1fr auto`, radius `14px`, `--n100`+`--in-inset`): waiting `opacity .72`, active `--n130` + `Preparing`, complete `Ready`, failed `Try again`. Note: `complete`/`failed` row states have no dedicated CSS rule beyond text. Fallback accent if `--blue` is missing: `#2d7df2` (≠ `--blue`, see §13).

### 8.6 Toast

Fixed, bottom `24px`, centred, `z-index 30`; pill, min-height `44px`, padding `10px 18px`, `max-width: min(560px, 100%−32px)`, `--float` + `--in-float`, 14px/1.3; 16px glyph (`complete`/`attention`/`milestone`); `data-tone=critical` → `--danger-ink` text. `role=status`, `aria-live=polite`.

### 8.7 Experiments

- **Cursor Studio** (`web/cursor-studio.html`): self-contained duplicate token set (`--canvas #0A0A0A`, `--card #101010`, `--card-hover #141414`, `--inset #0A0A0A`, `--selected #000000`, extra `--blue-light #93C5FD`, `--success #15803D`/`--success-ink #F0FDF4`), root `14px/400` with buttons at 500. Layout `232px` sticky sidebar + 2ptx grid of tiles; stage wells with live cursor preview (grab stage reacts to press), size slider `16–144px` step 4 (default `88px`, `--preview-size`) with its own mini progress track (`104×10px`); `CURSOR` watermark `21vw #0F0F0F`; copy/download per cursor, copy-set, success pill `#15803D` 1200ms, toast 1800ms. Breakpoints 850/620px.
- **Diether** (`web/diether.html`): full-bleed panda dither field (embedded 80×100 source in-page, Bayer-ordered 10-step HSL palette derived from the seed colour, level quantised with `floor(value×9 + bayer/16)`), translucent-free bottom dock (pill, `--float` + `--in-raise`, padding `7px 9px`) with 5 swatches (`#2563EB #60A5FA #38BDF8 #6366F1 #1E3A8A`, `18px` circle, pressed = black + `scale(1.14)` inner dot), custom colour input, and a play/pause motion toggle (starts paused under reduced motion). Pointer adds a `+0.16` glow within radius² `<150`. Cell size `clamp(round(min(w,h)/100), 6, 12)`.
- **`web/art.js`:** unreferenced donor shader (Shaders Studio pigment/`paintLayer` material, `mountArt`, WebGL2, fallback ground `#182332`). Not imported by any page — do not treat as product surface.

## 9. Interaction rules

- **Pointer:** pixel cursors everywhere (§7); press = `scale(.98)` in 90ms; hover only steps fill one rung (`--n140 → --float`, wells `--n100 → --n130`); disabled = `opacity .4` + native default cursor, no shadow. `-webkit-tap-highlight-color: transparent` globally.
- **Scrub:** the invisible native range owns the gesture — dragging anywhere on the 44px track jumps/​drags (thumb follows `--amount`, no transition on value, so pitch stays stable mid-drag); `touch-action: pan-y` preserves vertical scrolling; cursor switches pointer → grabbing while active. Live value on `input`, persisted value on `change` (§8.4).
- **Keyboard/focus:** `:focus-visible` = `outline: 0` + `0 0 0 3px rgba(242,242,242,.24)` + `--in-button` (soft ring, never a hard outline). The scrubber track lights via `:has(input:focus-visible)`. Step changes focus the new `h1`; settings re-renders refocus the active tab; picker and history use roving focus (§8.3/8.4); Cursor Studio nav uses arrows/Home/End with activation on move.
- **Feedback timing:** colour/shadow 120ms, press 90ms, entrances 220ms, toast 320ms-in/4–6s-out, hover sound throttled to one per 90ms and only for mouse pointers entering a button (not moving within it). Permission polling every 750ms for up to 120s while awaiting a grant.
- **Scrolling:** native everywhere; only `.page`, `.history-list`, `.history-detail`, `.practice-output`, picker menu scroll, all with thin `#2a2a2a` scrollbars where specified.

## 10. Accessibility

- **Contrast:** `--ink #f2f2f2` on `#000000`/`#0a0a0a` is the primary pairing; `--ink-2 #8c8c8c` at 12–16px is secondary text; `--ink-3 #5c5c5c` if used must stay decorative/disabled. `--danger-ink #f87171` only for error text on dark wells. Blue `#2563eb` carries white/ink labels on primary buttons. (No contrast ratios are asserted in code; verify before shipping new pairings.)
- **Focus:** always visible per §9; never remove the ring without replacing it. Targets ≥44px in product UI (exceptions in experiments, §13).
- **Reduced motion:** present and layered (§6) — CSS kill-switch plus per-canvas JS behaviour. `scroll-behavior: auto` forced under reduced motion.
- **Semantics:** `role=status`/`aria-live=polite` for status, toast, practice output, history detail; `role=img` + label on the meter; decorative canvases `aria-hidden` with text equivalents (readout, model rows); picker listbox pattern; `aria-current`/`aria-pressed`/`aria-selected`/`aria-expanded` states drive visuals. Icon glyphs are `aria-hidden` — icon-only controls must carry `aria-label` (sound previews, stepper, icon buttons in Cursor Studio do).
- **Absent:** no `prefers-contrast`, `forced-colors`, or light-mode handling — dark-only is a deliberate constraint, documented here so it is a choice, not an oversight.

## 11. Do / Don't

**Do:** use the token ladder and inner-shadow ladder as-is; keep nested surfaces darker than parents; Blue 650 only, and only for action/progress/identity; draw with pixel pitch (5px scrubber, physical waveform cells, 9×9 icons); enumerate colours from `--blue` channels instead of inventing blues; keep entrances opacity-only at 220ms; keep measured values (bytes, level) real and tabular; pause every canvas when hidden.

**Don't:** add borders, dividers, hairlines, or outer shadows; add `transition: all`, bounce/spring, hover lift/scale-up, or layout animation; introduce hues outside the neutral ladder + Blue 650 (+ granted-green/error-red text); nest a lighter surface inside a darker one (except with `--in-float` semantics above a page); use `--warning-surface`/`--danger-surface`/`--in-warning`/`--in-danger`/`--ink-3`/`--w-strong`/`--r-card`/`--s*` as if they were live conventions — they are defined-but-unused (§13); fake waveform/progress data; recolour or sandbox the panda; set pixel cursors on disabled or text controls.

## 12. File map

| File | Owns |
|---|---|
| `web/style.css` | All product tokens, type, surfaces, components, breakpoints, reduced-motion CSS |
| `web/index.html` | Shell markup, font preloads, `theme-color`, mounts `onboarding.js` |
| `web/onboarding.js` | Screen structure/states for onboarding + workspace (Dashboard/History/Settings), permission & runtime wiring, toast, sound triggers |
| `web/icons.js` | 9×9 product glyph bitmaps + `pixelIcon()` renderer |
| `web/waveform.js` | Centre-out measured meter (canvas, smoothing, trail/peaks) |
| `web/shader.js` | Blue 650 pixel identity field (WebGL2 + 2D fallback), used in onboarding identity + workspace sidebar |
| `web/download.js` | Model download stage: pixel progress, throughput, dither tip, downsampled model logos |
| `web/controls.js` | Behaviour for pixel scrubber and custom picker (presentation in `style.css`) |
| `web/sound.js` | Interface sound cues, priorities, volume/blocked gates |
| `web/cursors/*.svg` | Pixel cursors (arrow/pointer/grab/grabbing) |
| `web/assets/brand/*`, `web/assets/fonts/*` | Panda + model marks; Vinci & Instrument Sans |
| `web/cursor-studio.html` | Self-contained cursor-pack experiment (own tokens/icons) |
| `web/diether.html` | Self-contained panda-dither experiment (own tokens, embedded source data) |
| `web/art.js` | Unreferenced donor pigment shader — not a product surface |
| `macos/Superflow/Design/*` + `src-tauri/` | Native SwiftUI mirror of this system (`Tokens.swift`, `Lit.swift` inner shadows, `Surfaces.swift` Slab/Pill/Card) and the notch panel — parallel implementation, values mostly aligned, drifts in §13 |

## 13. Known drift & ambiguities (code vs. old spec vs. experiments)

1. **Canvas moved:** old spec said `--canvas #0A0A0A`; shipped CSS is `#000000` (and `--card` dropped `#101010 → #0a0a0a`). `web/index.html` still declares `theme-color #0A0A0A`.
2. **Primary changed:** old spec said pure black + `--in-action`; shipped primary is Blue 650 + `--in-blue`. Black primary survives only in Cursor Studio.
3. **Dead tokens:** `--s1…s24`, `--r-card`, `--r-inset`, `--ease-in-out`, `--w-strong`, `--ink-3`, `--in-action` (main), `--warning-surface`, `--danger-surface`, `--in-warning`, `--in-danger` have zero product uses. Permission restricted/inconsistent/denied render neutral, not orange/red slabs.
4. **Fallback mismatch:** `web/download.js` falls back to `#2d7df2` when `--blue` is missing; `web/shader.js` correctly falls back to `#2563eb`.
5. **Cursor gaps:** `grab.svg` is unused in product CSS; text inputs use native `text` cursor; hotspots differ between `style.css` (`4 4`) and Diether (`3 3`).
6. **44px rule vs. experiments:** Diether swatches/dock buttons are `38px` (36px ≤580px); Cursor Studio icon buttons are `40px`. Product UI holds ≥44px.
7. **Download row states:** JS sets `data-state=complete|failed`, but CSS only styles `waiting`/`active` — completeness is conveyed by text only.
8. **Duplicate radius declarations:** `.sidebar` and `.page` in `web/style.css` declare `border-radius` twice (later `28px` all-corners wins over the intended square inner join) — harmless at `gap: 0` but should be cleaned up.
9. **Native mirror drift:** `macos/Superflow/Design/Tokens.swift` uses `blue650 #2159E2` (web: `#2563EB`), `control #121212/#141414`, `danger #E5484D`, `success #7ED69A`, and spring motion (`morph: stiffness 380, damping 40`; enter `0.32s`) with no web counterpart. Treat web as canonical until reconciled.
10. **`web/art.js`** is dead code (no imports); its `#182332` fallback ground appears nowhere else.

## Review checklist

- Canvas dark under every OS appearance; no light mode/theme switch. Nesting correct, no borders/outer shadows, inner lighting soft.
- Local Vinci (italic-only) + variable Instrument Sans load; weights stay within 400/450 (500 only in experiments).
- Pixel pitch stable at native scale: scrubber 5px, waveform cells, shader `3×ratio`, panda unmodified.
- Permission, loading, empty, error, and recovery states explicit and usable; focus ring visible on every interactive element.
