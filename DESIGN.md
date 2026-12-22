# Superflow design system

The live app is the Tauri window and the nonactivating macOS recording panel. The reference is the redesigned side of the supplied Superflow comparison. Its comparison controls and demonstration content stay outside the product.

## Materials

Use the day and night palettes in [frostbit.css](web/frostbit.css). Light (day) is the default, even when macOS is dark. Settings, General, Appearance is the first group and offers Light, Dark and Match macOS as live miniatures ([theme.js](web/theme.js)). [theme-boot.js](web/theme-boot.js) sets the sky before first paint. The macOS title bar follows the choice. The recording panel stays dark. The night reading tint in [style.css](web/style.css) is denser to protect white text over the horizon. Ink, secondary ink and metadata ink carry the hierarchy. Disabled ink is only for disabled controls. Status colors require a label or icon on a badge.

Draw the window sky with [pixels.js](web/pixels.js) using five flat stops, 3px squares and the ordered Bayer matrix. Leave 12px of open sky around and between sheets. Use 34px blur on sheets, 7px on lenses and 48px on menus. Keep filters on siblings. Within sheets use translucent panes and a thin inset rim. The primary button alone uses solid ink. Follow the pointer with the rim. Use reduced transparency or increased contrast to replace glass with a dense reading surface.

Use 7px keys, 14px rows, 18px panes, 28px sheets and pill controls. Use 4, 8, 12, 16, 24, 32, 48 and 96px spacing. Keep a maximum of eight filters in view.

## Type and marks

Use locally bundled variable Instrument Sans at 450 for titles, values, speech and labels, 400 for descriptions and metadata. Display type scales up to 72px, titles are 28px, speech 24–34px, labels 14px and metadata 12.5px. Use tabular numerals. The raster source may use 600 to retain thin strokes. Use the raster stencil for the wordmark and favicon.

Use Geist Mono for real text art. The microphone is the empty and setup motif. Waves and the dock meter use actual microphone levels. The ramp is ` .:-=+*#%@`. Keep ASCII in its own space. Use the dither pour for progress, with byte counts and status in readable text. Use hand-drawn 16px stroke icons. Preserve model vendor marks.

## Layout

Setup places identity and one step in separate sheets with stable navigation. On compact windows identity becomes a header. The dashboard has a 252px navigation sheet, a central transcript sheet, separate activity sheets in a 292px rail and a centered recording lens. Below 1080px Activity opens as a sheet. Below 740px Menu opens navigation. History and Settings use the remaining width for lists and forms. The native panel uses behind-window material with a night tint, a rim and a monospaced level display to fit the physical camera area.
