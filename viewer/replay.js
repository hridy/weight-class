// Loads the engine (compiled to WebAssembly) and re-simulates a match log.
// Used by the page (viewer.js) and by the command-line check (verify.mjs).

// Field offsets inside one frame of state. These mirror HEADER and FIGHTER
// in wasm/src/lib.rs; loadEngine checks the lengths still agree.
export const H = {
  frame: 0, round: 1, roundFrame: 2, wins0: 3, wins1: 4, phase: 5,
  intermissionLeft: 6, winner: 7, timeLeft: 8, gap: 9, stageWidth: 10,
};
export const HEADER_LEN = 11;
export const F = {
  x: 0, y: 1, vx: 2, vy: 3, facing: 4, hp: 5, maxHp: 6, status: 7,
  statusLeft: 8, move: 9, attackPhase: 10, phaseLeft: 11, hasHit: 12,
  airborne: 13, crouching: 14, guard: 15, walking: 16, landLag: 17,
  intent: 18, intentPending: 19, halfWidth: 20, height: 21,
  reach: 22, hitLo: 23, hitHi: 24, shoots: 25,
};
export const FIGHTER_LEN = 26;
// One block per owner, after the two fighters.
export const P = { alive: 0, x: 1, vx: 2, ttl: 3, halfWidth: 4, lo: 5, hi: 6 };
export const PROJECTILE_LEN = 7;
export const PROJECTILES_AT = HEADER_LEN + 2 * FIGHTER_LEN;
export const PHASE = { playing: 0, intermission: 1, over: 2 };
export const STATUS = { free: 0, attack: 1, hitstun: 2, blockstun: 3, knockdown: 4 };
export const MOVES = ['light', 'heavy', 'low_kick', 'overhead', 'throw', 'special', 'air_kick'];

export async function loadEngine(bytes) {
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const wc = instance.exports;
  if (
    wc.wc_header_len() !== HEADER_LEN || wc.wc_fighter_len() !== FIGHTER_LEN ||
    !wc.wc_projectile_len || wc.wc_projectile_len() !== PROJECTILE_LEN
  ) {
    throw new Error('engine.wasm and replay.js disagree about the state layout. Rebuild with ./build.sh.');
  }
  return wc;
}

function putText(wc, parts) {
  const bytes = parts.map((p) => new TextEncoder().encode(p));
  const total = bytes.reduce((n, b) => n + b.length, 0);
  if (total > wc.wc_text_len()) throw new Error('name too long: ' + parts.join(', '));
  const buf = new Uint8Array(wc.memory.buffer, wc.wc_text_ptr(), total);
  let at = 0;
  for (const b of bytes) {
    buf.set(b, at);
    at += b.length;
  }
  return bytes.map((b) => b.length);
}

function hex32(n) {
  return (n >>> 0).toString(16).padStart(8, '0');
}

// Runs the whole match from its recorded inputs and keeps the state after
// every frame, so the page can jump to any frame instantly.
//
// Returns { frames, count, stateLen, hash, hashOk, problems }.
// frames[i * stateLen ...] is the state after i steps (so index 0 is the
// starting position and index count - 1 is the final state).
export function simulate(wc, log) {
  const cfg = log.fight_config;
  const [len0, len1] = putText(wc, log.characters);
  const ok = wc.wc_new(
    cfg.round_frames, cfg.rounds_to_win, cfg.max_rounds, cfg.intermission_frames, cfg.start_offset, len0, len1,
  );
  if (!ok) throw new Error('this engine build does not know the characters ' + log.characters.join(' and '));

  const actionIndex = new Map();
  const indexOf = (name) => {
    if (!actionIndex.has(name)) {
      const [len] = putText(wc, [name]);
      actionIndex.set(name, wc.wc_action_index(len));
    }
    const i = actionIndex.get(name);
    if (i < 0) throw new Error('unknown action in log: ' + name);
    return i;
  };

  const stateLen = wc.wc_state_len();
  const capacity = log.total_frames + 2;
  const frames = new Int32Array(capacity * stateLen);
  const read = (slot) => {
    // Re-wrap every time: the module's memory can move if it grows.
    frames.set(new Int32Array(wc.memory.buffer, wc.wc_state_ptr(), stateLen), slot * stateLen);
  };

  read(0);
  let count = 1;
  let next = 0;
  let frame = 0;
  // The same loop as replay() in engine/src/replay.rs.
  while (frames[(count - 1) * stateLen + H.phase] !== PHASE.over && frame <= log.total_frames && count < capacity) {
    const inputs = [-1, -1];
    while (next < log.inputs.length && log.inputs[next].frame === frame) {
      const r = log.inputs[next];
      inputs[r.fighter] = indexOf(r.action);
      next += 1;
    }
    wc.wc_step(inputs[0], inputs[1]);
    read(count);
    count += 1;
    frame = frames[(count - 1) * stateLen + H.frame];
  }

  const hash = hex32(wc.wc_hash_hi()) + hex32(wc.wc_hash_lo());
  const last = (count - 1) * stateLen;
  const problems = [];
  if (next < log.inputs.length) problems.push(`${log.inputs.length - next} recorded inputs were never used`);
  if (frames[last + H.phase] !== PHASE.over) problems.push('the match did not finish');
  if (frames[last + H.frame] !== log.total_frames) {
    problems.push(`ended on frame ${frames[last + H.frame]}, the log says ${log.total_frames}`);
  }
  const winner = frames[last + H.winner];
  if ((winner < 0 ? null : winner) !== log.winner) problems.push('the winner differs from the log');
  const hashOk = hash === String(log.final_hash).toLowerCase();
  return { frames, count, stateLen, hash, hashOk, problems };
}
