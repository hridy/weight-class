# Sprite skins

Put a skin for a character in `skins/<character>/` (for example
`skins/brawler/`): a sprite sheet and a `skin.json` that maps engine states to
cells in the sheet. The format and the list of state names are at the top of
[`../skins.js`](../skins.js).

No skin is bundled yet, so the viewer draws rectangles. When a skin is
present, a "Sprites" toggle appears next to "Hit areas".

A skin is only a costume. The engine's boxes decide what hits, and they will
not line up exactly with the art, so leave "Hit areas" on when you care about
why something connected.

Only add art you have the right to redistribute under this repository's MIT
licence terms (public domain or CC0 is simplest), and name it in the skin's
`credit` field.
