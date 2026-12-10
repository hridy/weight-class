// Optional sprite skins. A skin is a folder, viewer/skins/<character>/, with
// a sprite sheet and a skin.json that says which frames show which state.
// Sprites are only a costume: the engine's boxes decide what hits, and the
// "Hit areas" toggle keeps drawing them on top. With no skin for a
// character, the viewer falls back to plain rectangles.
//
// skin.json:
// {
//   "images": ["fighter1.png", "fighter2.png"],   one sheet per side, or
//   "image": "sheet.png",               one sheet, hue-shifted for fighter 2
//   "credit": "Name of the art and its licence",
//   "frame": { "w": 32, "h": 64 },      size of one cell in the sheet
//   "feet": { "x": 16, "y": 64 },        where the feet are inside a cell
//   "standing_height": 56,               pixel height of the standing figure
//   "faces": "right",                    which way the art faces
//   "animations": {
//     "idle":  { "frames": [[0, 0]], "fps": 6 },      cells as [column, row]
//     "knockdown_ground": { "frames": [[4, 5, 2]] },  a third number: cells wide
//     "walk_forward": { "frames": [[1, 0], [2, 0]], "fps": 10 },
//     "light": { "startup": [[0, 2]], "active": [[1, 2]], "recovery": [[0, 2]] }
//   }
// }
//
// State names, each falling back to the next in its list if missing:
export const FALLBACKS = {
  idle: [],
  walk_forward: ['idle'],
  walk_back: ['walk_forward', 'idle'],
  crouch: ['idle'],
  block_high: ['idle'],
  block_low: ['crouch', 'block_high', 'idle'],
  blockstun_high: ['block_high', 'idle'],
  blockstun_low: ['block_low', 'crouch', 'idle'],
  jump_rise: ['jump', 'idle'],
  jump_fall: ['jump', 'idle'],
  landing: ['crouch', 'idle'],
  hitstun: ['idle'],
  knockdown_air: ['hitstun', 'idle'],
  knockdown_ground: ['hitstun', 'idle'],
  // Attacks, named after the engine's moves.
  light: ['idle'],
  heavy: ['light', 'idle'],
  low_kick: ['light', 'idle'],
  overhead: ['heavy', 'light', 'idle'],
  throw: ['light', 'idle'],
  special: ['heavy', 'light', 'idle'],
  air_kick: ['light', 'jump_fall', 'jump', 'idle'],
};

function loadImage(url) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('could not load ' + url));
    img.src = url;
  });
}

// A copy of the sheet with every colour's hue turned, so two fighters
// using the same character can be told apart.
function hueShifted(img, degrees) {
  const canvas = document.createElement('canvas');
  canvas.width = img.width;
  canvas.height = img.height;
  const c = canvas.getContext('2d');
  c.drawImage(img, 0, 0);
  const data = c.getImageData(0, 0, canvas.width, canvas.height);
  const px = data.data;
  const a = (degrees * Math.PI) / 180;
  const cos = Math.cos(a);
  const sin = Math.sin(a);
  // Rotation about the grey axis of the RGB cube.
  const k = (1 - cos) / 3;
  const s = sin / Math.sqrt(3);
  for (let n = 0; n < px.length; n += 4) {
    const [r, g, b] = [px[n], px[n + 1], px[n + 2]];
    px[n] = r * (cos + k) + g * (k - s) + b * (k + s);
    px[n + 1] = r * (k + s) + g * (cos + k) + b * (k - s);
    px[n + 2] = r * (k - s) + g * (k + s) + b * (cos + k);
  }
  c.putImageData(data, 0, 0);
  return canvas;
}

const cache = new Map();

// Resolves to a skin, or null if the character has none.
export function loadSkin(character) {
  if (!/^[a-z0-9_-]+$/.test(character)) return Promise.resolve(null);
  if (!cache.has(character)) {
    const dir = `skins/${character}/`;
    cache.set(character, (async () => {
      try {
        const res = await fetch(dir + 'skin.json');
        if (!res.ok) return null;
        const def = await res.json();
        if (def.images) {
          return { def, sheets: await Promise.all(def.images.slice(0, 2).map((name) => loadImage(dir + name))) };
        }
        const img = await loadImage(dir + def.image);
        return { def, sheets: [img, hueShifted(img, def.second_fighter_hue ?? 150)] };
      } catch (err) {
        console.warn('skin for ' + character + ' not used:', err.message);
        return null;
      }
    })());
  }
  return cache.get(character);
}

function find(def, name) {
  for (const n of [name, ...(FALLBACKS[name] || [])]) {
    if (def.animations[n]) return def.animations[n];
  }
  return null;
}

// Picks the cell to draw.
//   state: one of the names above
//   info.tick: the match frame number, for looping animations
//   info.phase: 'startup' | 'active' | 'recovery' for attacks
//   info.progress: 0..1 through that phase (or through the state)
export function pickCell(def, state, info) {
  const anim = find(def, state);
  if (!anim) return null;
  let frames = anim.frames;
  if (info.phase && anim[info.phase]) frames = anim[info.phase];
  else if (!frames) frames = anim.startup || anim.active || anim.recovery;
  if (!frames || !frames.length) return null;
  let n;
  if (anim.fps && !info.phase && !anim.once) n = Math.floor((info.tick * anim.fps) / 60) % frames.length;
  else n = Math.min(frames.length - 1, Math.floor((info.progress || 0) * frames.length));
  return frames[n];
}

// Draws one cell with the feet at (x, feetY), scaled so the standing figure
// is `standPx` tall on screen.
export function drawCell(ctx, skin, fighter, cell, x, feetY, standPx, facing) {
  const { def, sheets } = skin;
  const scale = standPx / def.standing_height;
  const flip = (def.faces === 'left' ? -1 : 1) * facing < 0;
  ctx.save();
  ctx.imageSmoothingEnabled = false;
  ctx.translate(x, feetY);
  ctx.scale(flip ? -scale : scale, scale);
  // A cell that is several cells wide is centred on the fighter.
  const span = cell[2] || 1;
  const w = def.frame.w * span;
  ctx.drawImage(
    sheets[fighter],
    cell[0] * def.frame.w, cell[1] * def.frame.h, w, def.frame.h,
    span > 1 ? -w / 2 : -def.feet.x, -def.feet.y, w, def.frame.h,
  );
  ctx.restore();
}
