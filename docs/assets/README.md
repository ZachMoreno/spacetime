# Brand assets

The wordmark ships in two inks so the README reads on either GitHub theme. The
suffix names the **ink**, not the theme the file appears in — the light (white)
wordmark is the one a dark background needs:

| File | Ink | Shown on |
|---|---|---|
| `spacetime-wordmark-dark.png` | black | light backgrounds (GitHub light theme, the default) |
| `spacetime-wordmark-light.png` | white | dark backgrounds (GitHub dark theme) |

The README selects between them with a `<picture>` element whose `<source>` is
gated on `prefers-color-scheme: dark`, so the browser picks; nothing about it is
GitHub-specific.

Both have transparent backgrounds — a white-filled canvas would defeat the point
of the white variant. They are 2211x410 and render at 520px wide, so they stay
crisp on high-DPI displays.

`spacetime-icon.svg` is the app icon: the mark alone, on dark slate.
`scripts/icons.py` draws it and every platform's icons.

The lettering is [Bricolage Grotesque](https://github.com/ateliertriay/bricolage)
Bold, under the Open Font License. The website uses it for headings too.
