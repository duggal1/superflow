# macOS UI versus custom UI

Native behavior, custom visible controls. Preserve macOS permission sheets, accessibility, input methods, text selection, clipboard, window management and native glass. Never imitate OS security dialogs.

## Product controls
- Buttons: custom appearance, rounded full, black canvas, card #0A0A0A, outside controls #0D0D0D, internal controls #101010 and hover #141414. Blue primary #2563EB, inner light only. Keep keyboard focus outlines, 44px hit areas and Standard cursor assets. No stock chrome, borders or external shadows.
- Slider: adapt Shaders Studio's liquid scrubber interaction (src/ui/controls.tsx): immediate drag, keyboard arrow/Home/End, bounded value, stable label and tabular percentage. Superflow adds a 20px near-black recessed trough with a 44px hit target, a single quiet 4px lane of fixed-pitch 3px blue pixels, and a 10×14px ice-blue stepped marker. No chunky blue block, no second card; label, track, and tabular percentage share one row. Real range input supplies accessible semantics; default rendering is hidden. No easing while dragging, no per-frame polling. Interface volume changes the actual Web Audio gain immediately, commits at change, and persists in SQLite; native alert gain reads the same saved setting. On failure restore committed value.
- Dropdown: adapt Shaders Studio's Picker (src/ui/Picker.tsx): custom trigger, explicit selection, compact floating glass with one inset surface, quiet text, a single tiny pixel selection mark, arrow/Home/End, Escape, outside dismissal, focus restoration. No native select popup. Hover-sound setting is the first real use. Scroll and resize dismiss to avoid stale geometry. Selected option communicates text and aria-selected, not color alone.
- Toggles and segments: keep custom buttons with explicit accessible state. No invented settings just to showcase a component.
- Motion: 140ms hover, 90ms press, 190ms release, 200ms menu entrance with existing liquid easing. No new animation dependency. Reduced motion and transparency respected.
- Native notch: retain Swift nonactivating panel and native glass; never substitute a browser popup for the notch.

## Sound layout
One Sound surface. Interface sounds, Interface volume, Hover sound, then compact preview actions. Shared label and control columns; no nested decorative row cards. Blue is restricted to the active pixel track, selected marks and real primary actions. Menu closes if its trigger is removed or disabled. Keep all five real previews; no decorative dummy slider or duplicate stock control.

## Acceptance
Test keyboard, drag extrema, disabled state, focus, menu dismissal, selection and persisted sound volume. Inspect both narrow and desktop layouts. Actual macOS rendering/audio/FPS remain a device acceptance gate; a browser test is not physical proof.

Reference: Shaders Studio main tree fb6b3327076e3683b4ca2a500ce376a860299e1d, src/ui/controls.tsx, src/ui/Picker.tsx, src/styles.css, DESIGN.md. Adapted behavior and proportions, not copied colors or React dependencies.
