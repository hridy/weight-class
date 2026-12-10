// The replay viewer page. The whole match is re-simulated when a log is
// loaded (see replay.js), so playback and scrubbing only read stored frames.
import {
  loadEngine, simulate, H, F, P, HEADER_LEN, FIGHTER_LEN, PROJECTILE_LEN, PROJECTILES_AT, PHASE, STATUS, MOVES,
} from './replay.js';
import { loadSkin, pickCell, drawCell } from './skins.js';
import { poseFor, drawRig } from './rig.js';

const $ = (id) => document.getElementById(id);
const W = 1000;
const ARENA_H = 440;
const TIMELINE_H = 40;
const FLOOR = 372;
const COLORS = ['#f0a23b', '#45c7bd'];
const TEXT = '#e9e6dd';
const DIM = '#9097a6';
const MONO = 'ui-monospace, "SF Mono", Menlo, Consolas, monospace';
const SANS = 'system-ui, -apple-system, "Segoe UI", sans-serif';
const SPARK_FRAMES = 18;
const MAX_LISTED = 40;

const arena = $('arena');
const timeline = $('timeline');
const ctx = arena.getContext('2d');
const tl = timeline.getContext('2d');
const dpr = Math.min(window.devicePixelRatio || 1, 3);
for (const [canvas, c, h] of [[arena, ctx, ARENA_H], [timeline, tl, TIMELINE_H]]) {
  canvas.width = W * dpr;
  canvas.height = h * dpr;
  c.setTransform(dpr, 0, 0, dpr, 0, 0);
}

let engine = null;
let engineError = null;
let match = null; // { log, run, hits, roundEnds, decisions: [[], []] }
let pos = 0; // playback position in frames, fractional while playing
let playing = false;
let lastTick = 0;
let drawnFrame = -1;
let panelKeys = ['', ''];
let skins = [null, null]; // sprite skins for the two fighters, when their characters have one

// ---------- loading ----------

function showError(message) {
  $('error').textContent = message;
  $('drop').hidden = false;
}

function prepare(log, run) {
  const landed = new Set(log.inputs.map((r) => r.fighter + ':' + r.frame));
  const decisions = [[], []];
  for (const d of log.decisions) {
    decisions[d.fighter].push({ ...d, landed: landed.has(d.fighter + ':' + d.apply_frame) });
  }
  return {
    log,
    run,
    last: run.count - 1,
    // Fighters start each match standing, so frame 0 gives the standing height.
    standHeights: [0, 1].map((i) => run.frames[HEADER_LEN + i * FIGHTER_LEN + F.height]),
    hits: log.events.filter((e) => e.type === 'hit'),
    roundEnds: log.events.filter((e) => e.type === 'round_end'),
    decisions,
  };
}

function loadLog(text, label) {
  $('error').textContent = '';
  if (!engine) {
    showError(engineError || 'The engine is still loading. Try again in a moment.');
    return;
  }
  let log;
  try {
    log = JSON.parse(text);
    for (const key of ['characters', 'fight_config', 'inputs', 'decisions', 'events', 'total_frames', 'final_hash']) {
      if (!(key in log)) throw new Error(`this is not a match log (no "${key}" field)`);
    }
    match = prepare(log, simulate(engine, log));
  } catch (err) {
    showError('Could not load ' + label + ': ' + err.message);
    return;
  }
  const { run } = match;
  $('source').textContent = label;
  const check = $('check');
  if (run.hashOk && run.problems.length === 0) {
    check.className = 'check ok';
    check.textContent = `Replay verified: state hash ${run.hash} matches the log`;
  } else {
    check.className = 'check bad';
    const parts = run.problems.slice();
    if (!run.hashOk) parts.unshift(`state hash ${run.hash} here, ${log.final_hash} in the log`);
    check.textContent = 'Replay does NOT match the log: ' + parts.join('; ');
  }
  for (const i of [0, 1]) $('name' + i).textContent = `P${i + 1} · ${log.characters[i]}`;
  for (const id of ['play', 'back', 'fwd']) $(id).disabled = false;
  $('drop').hidden = true;
  timeline.setAttribute('aria-valuemin', '0');
  timeline.setAttribute('aria-valuemax', String(match.last));
  pos = 0;
  drawnFrame = -1;
  panelKeys = ['', ''];
  drawTimelineBase();
  setPlaying(true);

  // Sprites are optional and arrive a moment later; rectangles show until then.
  skins = [null, null];
  $('look-sprites').hidden = true;
  if ($('look').value === 'sprites') $('look').value = 'drawn';
  const current = match;
  Promise.all(log.characters.map(loadSkin)).then((found) => {
    if (match !== current) return;
    skins = found;
    $('look-sprites').hidden = !found.some(Boolean);
    $('credit').textContent = [...new Set(found.filter(Boolean).map((k) => k.def.credit).filter(Boolean))].join(' · ');
    drawnFrame = -1;
  });
}

async function loadUrl(url, label) {
  try {
    const res = await fetch(url);
    if (!res.ok) throw new Error('HTTP ' + res.status);
    loadLog(await res.text(), label);
  } catch (err) {
    showError('Could not fetch ' + label + ': ' + err.message);
  }
}

$('open').addEventListener('click', () => $('file').click());
$('file').addEventListener('change', async (e) => {
  const file = e.target.files[0];
  if (file) loadLog(await file.text(), file.name);
  e.target.value = '';
});
$('sample').addEventListener('click', () => loadUrl('sample/sample.json', 'sample/sample.json'));

const drop = $('drop');
window.addEventListener('dragover', (e) => {
  e.preventDefault();
  drop.hidden = false;
  drop.classList.add('over');
});
window.addEventListener('dragleave', (e) => {
  if (e.relatedTarget) return;
  drop.classList.remove('over');
  if (match) drop.hidden = true;
});
window.addEventListener('drop', async (e) => {
  e.preventDefault();
  drop.classList.remove('over');
  const file = e.dataTransfer.files[0];
  if (file) loadLog(await file.text(), file.name);
  else if (match) drop.hidden = true;
});

// ---------- playback ----------

function setPlaying(on) {
  if (on && match && pos >= match.last) pos = 0;
  playing = on && !!match;
  $('play').textContent = playing ? 'Pause' : 'Play';
  lastTick = performance.now();
}

function seek(frame) {
  if (!match) return;
  pos = Math.max(0, Math.min(match.last, frame));
}

$('play').addEventListener('click', () => setPlaying(!playing));
$('back').addEventListener('click', () => { setPlaying(false); seek(Math.floor(pos) - 1); });
$('fwd').addEventListener('click', () => { setPlaying(false); seek(Math.floor(pos) + 1); });
$('boxes').addEventListener('change', () => { drawnFrame = -1; });
$('look').addEventListener('change', () => {
  drawnFrame = -1;
  $('credit').hidden = $('look').value !== 'sprites';
});

window.addEventListener('keydown', (e) => {
  if (!match || e.metaKey || e.ctrlKey || e.altKey) return;
  const tag = e.target.tagName;
  if (tag === 'SELECT' || tag === 'INPUT') return;
  const step = e.shiftKey ? 10 : 1;
  if (e.key === ' ') {
    if (tag === 'BUTTON') return; // the focused button handles Space itself
    setPlaying(!playing);
  } else if (e.key === 'ArrowLeft') {
    setPlaying(false);
    seek(Math.floor(pos) - step);
  } else if (e.key === 'ArrowRight') {
    setPlaying(false);
    seek(Math.floor(pos) + step);
  } else if (e.key === 'Home') {
    seek(0);
  } else if (e.key === 'End') {
    setPlaying(false);
    seek(match.last);
  } else {
    return;
  }
  e.preventDefault();
});

function scrubTo(e) {
  const box = timeline.getBoundingClientRect();
  seek(Math.round(((e.clientX - box.left) / box.width) * match.last));
}
timeline.addEventListener('pointerdown', (e) => {
  if (!match) return;
  timeline.setPointerCapture(e.pointerId);
  scrubTo(e);
});
timeline.addEventListener('pointermove', (e) => {
  if (match && timeline.hasPointerCapture(e.pointerId)) scrubTo(e);
});

// ---------- reading a frame ----------

let base = 0;
const h = (k) => match.run.frames[base + k];
const f = (i, k) => match.run.frames[base + HEADER_LEN + i * FIGHTER_LEN + k];

function stateLabel(i) {
  const left = f(i, F.statusLeft);
  switch (f(i, F.status)) {
    case STATUS.attack:
      return `${MOVES[f(i, F.move)]} · ${['startup', 'active', 'recovery'][f(i, F.attackPhase)]} ${f(i, F.phaseLeft)}`;
    case STATUS.hitstun:
      return `hitstun ${left}`;
    case STATUS.blockstun:
      return `blockstun ${left}`;
    case STATUS.knockdown:
      return f(i, F.airborne) ? 'knocked down' : `knocked down ${left}`;
    default:
      if (f(i, F.airborne)) return f(i, F.vy) > 0 ? 'jump · rising' : 'jump · falling';
      if (f(i, F.landLag) > 0) return 'landing';
      if (f(i, F.guard) === 1) return 'block high';
      if (f(i, F.guard) === 2) return 'block low';
      if (f(i, F.crouching)) return 'crouch';
      if (f(i, F.walking) > 0) return 'walk forward';
      if (f(i, F.walking) < 0) return 'walk back';
      return 'idle';
  }
}

// ---------- drawing the arena ----------

function stripes(x, y, w, hgt) {
  ctx.save();
  ctx.beginPath();
  ctx.rect(x, y, w, hgt);
  ctx.clip();
  ctx.strokeStyle = 'rgba(255, 255, 255, 0.85)';
  ctx.lineWidth = 3;
  ctx.beginPath();
  for (let k = -hgt; k < w; k += 9) {
    ctx.moveTo(x + k, y + hgt);
    ctx.lineTo(x + k + hgt, y);
  }
  ctx.stroke();
  ctx.restore();
}

function drawStage(scale) {
  ctx.fillStyle = '#0d0f13';
  ctx.fillRect(0, 0, W, ARENA_H);
  // Distance marks every 1,000 stage units.
  ctx.fillStyle = '#1b1f27';
  for (let u = 1000; u < h(H.stageWidth); u += 1000) ctx.fillRect(u * scale, 70, 1, FLOOR - 70);
  ctx.fillStyle = '#171a21';
  ctx.fillRect(0, FLOOR, W, ARENA_H - FLOOR);
  ctx.fillStyle = '#3a4150';
  ctx.fillRect(0, FLOOR, W, 2);
}

function drawHud() {
  const cfg = match.log.fight_config;
  const barW = 390;
  for (const i of [0, 1]) {
    const hp = Math.max(0, f(i, F.hp));
    const frac = hp / f(i, F.maxHp);
    const x0 = i === 0 ? 30 : W - 30 - barW;
    ctx.fillStyle = '#232731';
    ctx.fillRect(x0, 18, barW, 16);
    ctx.fillStyle = COLORS[i];
    // Each bar empties towards its own edge of the screen.
    if (i === 0) ctx.fillRect(x0 + barW * (1 - frac), 18, barW * frac, 16);
    else ctx.fillRect(x0, 18, barW * frac, 16);
    ctx.strokeStyle = '#3a4150';
    ctx.lineWidth = 1;
    ctx.strokeRect(x0 + 0.5, 18.5, barW - 1, 15);

    ctx.font = `12px ${MONO}`;
    ctx.fillStyle = TEXT;
    ctx.textBaseline = 'alphabetic';
    ctx.textAlign = i === 0 ? 'left' : 'right';
    const edge = i === 0 ? x0 : x0 + barW;
    ctx.fillText(`P${i + 1} ${match.log.characters[i]}  hp ${hp}`, edge, 52);

    // One pip per round needed to win.
    const wins = h(i === 0 ? H.wins0 : H.wins1);
    for (let n = 0; n < cfg.rounds_to_win; n++) {
      const px = i === 0 ? x0 + barW - 8 - n * 18 : x0 + 8 + n * 18;
      ctx.beginPath();
      ctx.arc(px, 48, 5.5, 0, Math.PI * 2);
      if (n < wins) {
        ctx.fillStyle = COLORS[i];
        ctx.fill();
      } else {
        ctx.strokeStyle = '#5a6272';
        ctx.stroke();
      }
    }
  }
  ctx.textAlign = 'center';
  ctx.fillStyle = TEXT;
  ctx.font = `600 26px ${MONO}`;
  ctx.fillText(String(Math.ceil(h(H.timeLeft) / 60)).padStart(2, '0'), W / 2, 38);
  ctx.font = `11px ${MONO}`;
  ctx.fillStyle = DIM;
  ctx.fillText(`round ${h(H.round)}`, W / 2, 54);
}

// How far through its current state or attack phase fighter i is, from 0
// to 1. The engine reports frames left; frames spent come from looking back
// through the stored frames.
function progress(i, frame, key) {
  const at = (fr, k) => match.run.frames[fr * match.run.stateLen + HEADER_LEN + i * FIGHTER_LEN + k];
  const left = at(frame, key);
  let spent = 0;
  while (
    spent < 120 && frame - spent > 0 &&
    at(frame - spent - 1, F.status) === at(frame, F.status) &&
    at(frame - spent - 1, F.move) === at(frame, F.move) &&
    at(frame - spent - 1, F.attackPhase) === at(frame, F.attackPhase) &&
    at(frame - spent - 1, key) > at(frame - spent, key)
  ) spent += 1;
  return spent / Math.max(1, spent + left);
}

// Fighter i's state by name, with how far through it the fighter is. Both
// the drawn figures and the sprite skins are posed from this.
function fighterState(i, frame) {
  const info = { tick: frame, airborne: f(i, F.airborne) === 1 };
  let state;
  const guard = f(i, F.guard);
  switch (f(i, F.status)) {
    case STATUS.attack:
      state = MOVES[f(i, F.move)];
      info.phase = ['startup', 'active', 'recovery'][f(i, F.attackPhase)];
      info.progress = progress(i, frame, F.phaseLeft);
      break;
    case STATUS.hitstun:
      state = 'hitstun';
      info.progress = progress(i, frame, F.statusLeft);
      break;
    case STATUS.blockstun:
      state = guard === 2 ? 'blockstun_low' : 'blockstun_high';
      info.progress = progress(i, frame, F.statusLeft);
      break;
    case STATUS.knockdown:
      state = f(i, F.airborne) ? 'knockdown_air' : 'knockdown_ground';
      info.progress = f(i, F.airborne) ? 0 : progress(i, frame, F.statusLeft);
      break;
    default:
      if (f(i, F.airborne)) state = f(i, F.vy) > 0 ? 'jump_rise' : 'jump_fall';
      else if (f(i, F.landLag) > 0) state = 'landing';
      else if (guard === 1) state = 'block_high';
      else if (guard === 2) state = 'block_low';
      else if (f(i, F.crouching)) state = 'crouch';
      else if (f(i, F.walking) > 0) state = 'walk_forward';
      else if (f(i, F.walking) < 0) state = 'walk_back';
      else state = 'idle';
  }
  return { state, info };
}

// The sprite cell for fighter i on this frame, or null if sprites are off
// or its character has no skin.
function spriteCell(i, frame) {
  const skin = skins[i];
  if (!skin || $('look').value !== 'sprites') return null;
  const { state, info } = fighterState(i, frame);
  return pickCell(skin.def, state, info);
}

// Draws fighter i as a jointed figure.
function drawFigure(i, frame, x, feet, scale) {
  const { state, info } = fighterState(i, frame);
  const stand = match.standHeights[i];
  if (info.phase) {
    // A shooter has no hit area of its own: it points an arm at shot height.
    info.target = f(i, F.shoots)
      ? { x: 0.46, lo: 0.5, hi: 0.68 }
      : {
        x: (f(i, F.halfWidth) + f(i, F.reach)) / stand,
        lo: f(i, F.hitLo) / stand,
        hi: f(i, F.hitHi) / stand,
      };
  }
  // A white flash for the first frames after being hit.
  let flash = 0;
  if (state === 'hitstun' || state === 'knockdown_air') flash = Math.max(0, 0.8 - (info.progress || 0) * 4);
  if (state === 'knockdown_air') {
    for (const e of match.hits) if (e.attacker !== i && frame - e.frame >= 0 && frame - e.frame < 5) flash = 0.8;
  }
  const shake = state === 'hitstun' && info.progress < 0.3 ? (frame % 2 ? 2 : -2) : 0;
  drawRig(ctx, poseFor(state, info), x + shake, feet, stand * scale, f(i, F.facing), { color: COLORS[i], flash, tick: frame + i * 20, character: match.log.characters[i] });
}

function drawFighter(i, scale, showBoxes, frame) {
  const x = f(i, F.x) * scale;
  const feet = FLOOR - f(i, F.y) * scale;
  const hw = f(i, F.halfWidth) * scale;
  const hgt = f(i, F.height) * scale;
  const facing = f(i, F.facing);
  const status = f(i, F.status);
  const phase = f(i, F.attackPhase);
  const airborne = f(i, F.airborne) === 1;
  const color = COLORS[i];

  // Shadow on the floor, smaller the higher the fighter is.
  const lift = Math.min(0.5, (FLOOR - feet) / 400);
  ctx.fillStyle = 'rgba(0, 0, 0, 0.5)';
  ctx.beginPath();
  ctx.ellipse(x, FLOOR + 5, hw * (1.15 - lift), 5 * (1 - lift), 0, 0, Math.PI * 2);
  ctx.fill();

  ctx.save();
  ctx.translate(x, feet);
  let top = -hgt; // where the label goes

  const cell = spriteCell(i, frame);
  const drawn = !cell && $('look').value === 'drawn';
  if (drawn) {
    ctx.restore();
    drawFigure(i, frame, x, feet, scale);
    ctx.save();
    ctx.translate(x, feet);
    if (status === STATUS.knockdown && !airborne) top = -hw * 1.1;
  } else if (cell) {
    // The sprite stands in for the rectangle. Height always uses the
    // standing size: the art itself shows crouching.
    ctx.restore();
    const standPx = match.standHeights[i] * scale;
    drawCell(ctx, skins[i], i, cell, x, feet, standPx, facing);
    // A small marker in the fighter's colour, so sides stay clear.
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.moveTo(x - 7, FLOOR + 14);
    ctx.lineTo(x + 7, FLOOR + 14);
    ctx.lineTo(x, FLOOR + 6);
    ctx.fill();
    ctx.save();
    ctx.translate(x, feet);
    if (status === STATUS.knockdown && !airborne) top = -hw * 1.1;
  } else if (status === STATUS.knockdown && !airborne) {
    // Flat on the floor.
    const len = hgt * 0.95;
    const thick = hw * 1.1;
    ctx.globalAlpha = 0.75;
    ctx.fillStyle = color;
    ctx.fillRect(-len / 2, -thick, len, thick);
    ctx.globalAlpha = 1;
    ctx.strokeStyle = '#0d0f13';
    ctx.strokeRect(-len / 2, -thick, len, thick);
    top = -thick;
  } else {
    ctx.save();
    if (status === STATUS.knockdown) {
      ctx.translate(0, -hgt / 2);
      ctx.rotate(-facing * 1.0);
      ctx.translate(0, hgt / 2);
    } else if (status === STATUS.hitstun) {
      ctx.translate(h(H.frame) % 2 ? 2 : -2, 0);
      ctx.rotate(-facing * 0.1);
    }
    ctx.globalAlpha = status === STATUS.attack && phase === 2 ? 0.55 : 1;
    ctx.fillStyle = color;
    ctx.fillRect(-hw, -hgt, hw * 2, hgt);
    ctx.globalAlpha = 1;
    // A dark notch on the front of the head shows which way it faces.
    ctx.fillStyle = '#0d0f13';
    ctx.fillRect(facing > 0 ? hw - 16 : -hw, -hgt + 14, 16, 9);
    if (status === STATUS.hitstun || status === STATUS.knockdown) stripes(-hw, -hgt, hw * 2, hgt);
    ctx.restore();

  }
  if (!(status === STATUS.knockdown && !airborne)) {
    const guard = f(i, F.guard);
    if (guard && !cell && !drawn) {
      const stunned = status === STATUS.blockstun;
      const gx = facing * (hw + 9);
      const [g0, g1] = guard === 1 ? [-hgt - 4, -hgt * 0.42] : [-hgt * 0.62, 0];
      ctx.fillStyle = stunned ? '#ffffff' : '#cfe3ff';
      const gw = stunned ? 10 : 6;
      ctx.fillRect(gx - gw / 2, g0, gw, g1 - g0);
    }

    if (status === STATUS.attack && showBoxes && !f(i, F.shoots)) {
      const bx = facing * hw;
      const bw = facing * f(i, F.reach) * scale;
      const by = -f(i, F.hitHi) * scale;
      const bh = (f(i, F.hitHi) - f(i, F.hitLo)) * scale;
      const rx = Math.min(bx, bx + bw);
      ctx.lineWidth = 2;
      if (phase === 0) {
        ctx.fillStyle = color;
        ctx.globalAlpha = 0.1;
        ctx.fillRect(rx, by, Math.abs(bw), bh);
        ctx.globalAlpha = 1;
        ctx.setLineDash([6, 4]);
        ctx.strokeStyle = TEXT;
      } else if (phase === 1) {
        ctx.fillStyle = f(i, F.hasHit) ? color : '#fff3c4';
        // Lighter over a sprite, so the art stays visible underneath.
        ctx.globalAlpha = cell || drawn ? 0.3 : f(i, F.hasHit) ? 0.45 : 0.9;
        ctx.fillRect(rx, by, Math.abs(bw), bh);
        ctx.globalAlpha = 1;
        ctx.strokeStyle = '#ffffff';
      } else {
        ctx.setLineDash([2, 4]);
        ctx.strokeStyle = '#6d7482';
      }
      ctx.strokeRect(rx, by, Math.abs(bw), bh);
      ctx.setLineDash([]);
    }
  }
  ctx.restore();

  // State label. The two labels sit on different lines so they stay
  // readable when the fighters are close together.
  const label = stateLabel(i);
  ctx.font = `12px ${MONO}`;
  ctx.textAlign = 'center';
  const ly = Math.max(134, feet + top - 12 - (i === 0 ? 18 : 0));
  const tw = ctx.measureText(label).width + 10;
  const lx = Math.max(tw / 2 + 2, Math.min(W - tw / 2 - 2, x));
  ctx.fillStyle = 'rgba(13, 15, 19, 0.8)';
  ctx.fillRect(lx - tw / 2, ly - 12, tw, 16);
  ctx.fillStyle = color;
  ctx.fillText(label, lx, ly);
}

// Shots in flight: a bright bolt with a fading tail, in the owner's colour.
function drawProjectiles(frame, scale, showBoxes) {
  for (const owner of [0, 1]) {
    const at = base + PROJECTILES_AT + owner * PROJECTILE_LEN;
    const fr = match.run.frames;
    if (!fr[at + P.alive]) continue;
    const x = fr[at + P.x] * scale;
    const lo = fr[at + P.lo] * scale;
    const hi = fr[at + P.hi] * scale;
    const hw = fr[at + P.halfWidth] * scale;
    const dir = Math.sign(fr[at + P.vx]) || 1;
    const y = FLOOR - (lo + hi) / 2;
    const ry = (hi - lo) * 0.2;
    for (let n = 4; n >= 1; n--) {
      ctx.globalAlpha = 0.5 / n;
      ctx.fillStyle = COLORS[owner];
      ctx.beginPath();
      ctx.ellipse(x - dir * n * hw * 0.9, y, hw * 1.1, ry * (1 - n * 0.15), 0, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.globalAlpha = 1;
    ctx.fillStyle = COLORS[owner];
    ctx.beginPath();
    ctx.ellipse(x, y, hw * 1.25, ry * (1 + 0.1 * Math.sin(frame * 0.9)), 0, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = '#fffbe8';
    ctx.beginPath();
    ctx.ellipse(x + dir * hw * 0.25, y, hw * 0.7, ry * 0.5, 0, 0, Math.PI * 2);
    ctx.fill();
    if (showBoxes) {
      ctx.strokeStyle = '#ffffff';
      ctx.lineWidth = 1.5;
      ctx.strokeRect(x - hw, FLOOR - hi, hw * 2, hi - lo);
    }
  }
}

function drawSparks(frame, scale) {
  for (const e of match.hits) {
    const age = frame - e.frame;
    if (age < 0 || age >= SPARK_FRAMES) continue;
    const d = 1 - e.attacker;
    const x = f(d, F.x) * scale; // follows the defender
    const y = FLOOR - f(d, F.y) * scale - f(d, F.height) * scale * 0.6;
    const fade = 1 - age / SPARK_FRAMES;
    ctx.globalAlpha = fade;
    if (age < 8) {
      ctx.strokeStyle = e.blocked ? '#cfe3ff' : '#ffffff';
      ctx.lineWidth = e.blocked ? 2 : 4;
      ctx.beginPath();
      ctx.arc(x, y, 10 + age * 3, 0, Math.PI * 2);
      ctx.stroke();
    }
    ctx.font = `600 ${e.blocked ? 13 : 18}px ${MONO}`;
    ctx.textAlign = 'center';
    ctx.fillStyle = e.blocked ? '#cfe3ff' : '#ffffff';
    const text = e.blocked ? (e.damage > 0 ? `blocked -${e.damage}` : 'blocked') : `-${e.damage}`;
    ctx.fillText(text, x, y - 34 - age * 1.5);
    ctx.globalAlpha = 1;
  }
}

function drawBanner(frame) {
  let text = null;
  if (h(H.phase) === PHASE.over) {
    const w = h(H.winner);
    const score = `${h(H.wins0)} to ${h(H.wins1)}`;
    text = w < 0 ? `Match drawn, ${score}` : `P${w + 1} wins the match, ${score}`;
  } else if (h(H.phase) === PHASE.intermission) {
    let end = null;
    for (const e of match.roundEnds) if (e.frame <= frame) end = e;
    if (end) {
      const how = end.timeout ? ' on time' : '';
      text = end.winner === null ? `Round ${end.round} drawn${how}` : `Round ${end.round} to P${end.winner + 1}${how}`;
    }
  }
  if (!text) return;
  ctx.fillStyle = 'rgba(13, 15, 19, 0.85)';
  ctx.fillRect(0, 64, W, 50);
  ctx.font = `600 26px ${SANS}`;
  ctx.textAlign = 'center';
  ctx.fillStyle = TEXT;
  ctx.fillText(text, W / 2, 98);
}

function drawArena(frame) {
  const scale = W / h(H.stageWidth);
  drawStage(scale);
  const showBoxes = $('boxes').checked;
  // Draw the attacker last so its hit area is never hidden.
  const order = f(0, F.status) === STATUS.attack && f(1, F.status) !== STATUS.attack ? [1, 0] : [0, 1];
  for (const i of order) drawFighter(i, scale, showBoxes, frame);
  drawProjectiles(frame, scale, showBoxes);
  drawSparks(frame, scale);
  drawHud();
  drawBanner(frame);
}

// ---------- timeline ----------

let timelineBase = null;

function drawTimelineBase() {
  const { last, hits, roundEnds, decisions, log } = match;
  const px = (frame) => (last ? (frame / last) * W : 0);
  tl.clearRect(0, 0, W, TIMELINE_H);
  tl.fillStyle = '#1a1d24';
  tl.fillRect(0, 0, W, TIMELINE_H);
  tl.fillStyle = '#2b303b';
  tl.fillRect(0, TIMELINE_H / 2, W, 1);
  // The pause after each round.
  for (const e of roundEnds) {
    tl.fillStyle = '#262a34';
    tl.fillRect(px(e.frame), 0, px(log.fight_config.intermission_frames), TIMELINE_H);
    tl.fillStyle = '#5a6272';
    tl.fillRect(px(e.frame), 0, 1, TIMELINE_H);
  }
  // Hits: fighter 1's go up, fighter 2's go down. Blocked hits are short.
  for (const e of hits) {
    const len = e.blocked ? 5 : 5 + Math.min(10, e.damage * 0.6);
    tl.globalAlpha = e.blocked ? 0.5 : 1;
    tl.fillStyle = COLORS[e.attacker];
    tl.fillRect(px(e.frame) - 1, e.attacker === 0 ? TIMELINE_H / 2 - len : TIMELINE_H / 2 + 1, 2, len);
  }
  tl.globalAlpha = 1;
  // Dots along the edges mark decisions that came with thinking text.
  for (const i of [0, 1]) {
    tl.fillStyle = COLORS[i];
    for (const d of decisions[i]) {
      if (d.thinking) tl.fillRect(px(d.observed_frame) - 1, i === 0 ? 1 : TIMELINE_H - 3, 2, 2);
    }
  }
  timelineBase = tl.getImageData(0, 0, timeline.width, timeline.height);
}

function drawTimeline(frame) {
  tl.putImageData(timelineBase, 0, 0);
  const x = match.last ? (frame / match.last) * W : 0;
  tl.fillStyle = '#ffffff';
  tl.fillRect(Math.max(0, Math.min(W - 2, x - 1)), 0, 2, TIMELINE_H);
  timeline.setAttribute('aria-valuenow', String(frame));
}

// ---------- decision panels ----------

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function updatePanel(i, frame) {
  const all = match.decisions[i];
  // Decisions are in time order, so count how many the fighter has started.
  let seen = 0;
  while (seen < all.length && all[seen].observed_frame <= frame) seen += 1;
  const newest = seen ? all[seen - 1] : null;
  // At the very end nothing more can land, so nothing is still pending.
  const pending = newest !== null && frame < newest.apply_frame && frame < match.last;
  const key = seen + (pending ? 'p' : '');
  if (key === panelKeys[i]) return;
  panelKeys[i] = key;

  let tokens = 0;
  let delay = 0;
  for (let n = 0; n < seen; n++) {
    tokens += all[n].tokens;
    delay += all[n].apply_frame - all[n].observed_frame;
  }
  $('stats' + i).textContent = seen
    ? `${seen} decisions · ${tokens} tokens · average delay ${(delay / seen).toFixed(1)} frames`
    : 'no decisions yet';

  const list = $('decisions' + i);
  list.textContent = '';
  if (!seen) {
    list.append(el('li', 'empty', 'Decisions appear here as the fighter makes them.'));
    return;
  }
  let markedLatest = false;
  for (let n = seen - 1; n >= Math.max(0, seen - MAX_LISTED); n--) {
    const d = all[n];
    const isPending = n === seen - 1 && pending;
    const li = el('li', isPending ? 'pending' : d.landed ? '' : 'void');
    if (!isPending && d.landed && !markedLatest) {
      li.classList.add('latest');
      markedLatest = true;
    }
    const row = el('div', 'row');
    row.append(
      el('span', 'action', d.action),
      el('span', 'meta', `${d.tokens} tok · f${d.observed_frame} → f${d.apply_frame}`),
    );
    li.append(row);
    if (d.thinking) li.append(el('p', 'thinking', d.thinking));
    if (isPending) {
      li.append(el('p', 'note', `Still deciding. Lands on frame ${d.apply_frame}, ${d.apply_frame - d.observed_frame} frames after it looked.`));
    } else if (!d.landed) {
      li.append(el('p', 'note', 'Never landed: the round ended first.'));
    }
    list.append(li);
  }
}

// ---------- main loop ----------

function render() {
  if (!match) return;
  const frame = Math.floor(pos);
  if (frame === drawnFrame) return;
  drawnFrame = frame;
  base = frame * match.run.stateLen;
  drawArena(frame);
  drawTimeline(frame);
  updatePanel(0, frame);
  updatePanel(1, frame);
  const secs = (frame / 60).toFixed(2);
  $('clock').textContent = `frame ${frame} of ${match.last} · ${secs}s`;
}

function tick(now) {
  if (playing) {
    const dt = Math.min(100, now - lastTick);
    pos += (dt / 1000) * 60 * Number($('speed').value);
    if (pos >= match.last) {
      pos = match.last;
      setPlaying(false);
    }
  }
  lastTick = now;
  render();
  requestAnimationFrame(tick);
}

// Exposed so the automated check (and the browser console) can look inside.
window.weightClass = {
  get match() { return match; },
  get frame() { return Math.floor(pos); },
  get playing() { return playing; },
  seek,
  setPlaying,
};

try {
  const res = await fetch('engine.wasm');
  if (!res.ok) throw new Error('HTTP ' + res.status);
  engine = await loadEngine(await res.arrayBuffer());
} catch (err) {
  engineError = 'engine.wasm could not be loaded (' + err.message + '). Run ./build.sh in the viewer folder first.';
  showError(engineError);
}
requestAnimationFrame(tick);
const linked = new URLSearchParams(location.search).get('log');
if (engine && linked) loadUrl(linked, linked);
