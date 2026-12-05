# Plan A — onboarding and visual foundation

Purpose: establish a dark-only macOS onboarding shell with real permission checks and a distinct art direction. Primary action: advance the current setup step. Secondary: back, repair permissions. Exclude meeting intelligence, dashboard and inference implementation until Plan B. States: welcome, permissions, model setup, key selection, practice, ready, denied/error/loading.

## Implementation order
1. Preserve superflow-2; pin donor revisions in REUSE.md. Read actual donor source and tests before porting.
2. Dark-only Soft Surface tokens. Black action pills, blue reserved for the waveform/mark and art. No theme toggle, border decoration or outer shadows. Native focus exception only. Serif display titles, system sans until a properly licensed bundled face is selected.
3. One artwork renderer: combine the donor's opaque dry-pigment material and a second restrained atmospheric depth pass. No pixelation in the painting. Render only on step/resize; no decorative permanent loop. Keep the visual transition under 550 ms and reduced motion static.
4. Port actual custom SVG cursors with scaled hotspots. Preserve native text selection. Introduce licensed Verdant sounds only after audition and provenance verification.
5. Reuse the prior onboarding order: welcome → permissions → local models → key → practice → ready. Microphone, accessibility, input monitoring only. Native checks, no simulated grants. Models and practice cannot complete until Plan B provides verified readiness and real transcription.
6. Native Swift bridge compiled into the app, not a separate TCC identity. Refresh permission status after returning from Settings. Keep one permission operation in flight.
7. Gate: inspect desktop layout, keyboard focus, contrast, denied permissions and real native setup. No fake progress or completed onboarding while runtime missing.

## Current boundary
The first increment implements welcome, permission setup and a truthful model-setup gate. No claim of a finished onboarding experience until Plan B wires model download, key capture and practice. Physical macOS validation remains required.
