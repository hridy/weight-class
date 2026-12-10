# Sprite skins

A skin for a character lives in `skins/<character>/`: one or two sprite
sheets and a `skin.json` that maps engine states to cells in the sheet. The
format and the list of state names are at the top of
[`../skins.js`](../skins.js). When a skin is present, "Pixel sprites"
appears in the viewer's "Fighters" menu. The default look is the figures
drawn in code by `../rig.js`, which need no art files.

A skin is only a costume. The engine's boxes decide what hits, and they do
not line up exactly with the art, so leave "Hit areas" on when you care about
why something connected.

## Bundled art

`brawler/` uses **MV Platformer Male (32x64)** by MoikMellah, published on
OpenGameArt (<https://opengameart.org/node/16466>) under CC0. `fighter1.png`
and `fighter2.png` are the pack's `ninja_full.png` sheet recoloured to the
viewer's two fighter colours. The pack has no kick frames, so `low_kick` uses
the crouching strike and `air_kick` the airborne strike.

Only add art you have the right to redistribute (public domain or CC0 is
simplest), and name it in the skin's `credit` field.
