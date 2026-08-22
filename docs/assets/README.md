# Brand assets

The wordmark is shipped in two inks so the README reads on either GitHub theme,
selected by `prefers-color-scheme` in a `<picture>` element:

| File | Ink | Shown on |
|---|---|---|
| `spacetime-wordmark-light.svg` | black | light backgrounds (GitHub light theme, default) |
| `spacetime-wordmark-dark.svg` | white | dark backgrounds (GitHub dark theme) |

Both must have a transparent background — a white-filled canvas defeats the
point of the dark variant. SVG is preferred; PNG works if the export is at
least 2x the display width (the README renders the wordmark at 520px wide).
