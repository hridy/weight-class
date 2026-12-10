// Fighters drawn in code: a small jointed figure posed from engine state.
//
// A pose says where the hips, hands and feet are and how far the torso
// leans. Elbows and knees are worked out from those (two-bone inverse
// kinematics). Everything is in "fighter space": the origin is between the
// feet, x points towards the opponent, y points up, and 1.0 is the standing
// height. That makes poses independent of screen size and of which way the
// fighter faces.
//
// During an attack's active frames the striking hand or foot is placed on
// the far edge of the engine's hit area, so what you see reaching is what
// the engine is testing.

const BUILD = {
  torso: 0.3,
  neck: 0.035,
  head: 0.082,
  upperArm: 0.165,
  foreArm: 0.165,
  thigh: 0.26,
  shin: 0.26,
};
// How thick each character is drawn, relative to the brawler. Height and
// reach come from the engine, so this is the only per-character art setting.
const BULK = { brawler: 1, duelist: 0.82, grappler: 1.35, slinger: 0.92 };

const ARM = BUILD.upperArm + BUILD.foreArm;
const LEG = BUILD.thigh + BUILD.shin;

// hip [x, y], lean (radians, forward is positive), hands and feet [x, y].
// "F" is the lead side (nearest the opponent), "B" the rear side.
const pose = (hip, lean, hF, hB, fF, fB, tilt = 0) => ({ hip, lean, hF, hB, fF, fB, tilt });

const STANCE = pose([0, 0.47], 0.14, [0.22, 0.74], [0.12, 0.68], [0.15, 0], [-0.15, 0]);
const CROUCH = pose([0, 0.29], 0.3, [0.2, 0.5], [0.1, 0.44], [0.17, 0], [-0.16, 0]);
const POSES = {
  idle: STANCE,
  crouch: CROUCH,
  landing: pose([0, 0.36], 0.25, [0.2, 0.55], [0.05, 0.5], [0.16, 0], [-0.16, 0]),
  block_high: pose([-0.03, 0.46], -0.04, [0.17, 0.9], [0.13, 0.76], [0.14, 0], [-0.16, 0], -0.1),
  block_low: pose([-0.02, 0.28], 0.2, [0.22, 0.3], [0.19, 0.48], [0.17, 0], [-0.16, 0]),
  jump_rise: pose([0, 0.5], 0.1, [0.16, 0.95], [-0.08, 0.9], [0.1, 0.16], [-0.1, 0.1]),
  jump_fall: pose([0, 0.5], 0.05, [0.22, 0.7], [-0.16, 0.72], [0.1, 0.06], [-0.08, 0.14]),
  hitstun: pose([-0.05, 0.45], -0.5, [0.02, 0.86], [-0.3, 0.62], [0.12, 0], [-0.2, 0], -0.4),
  knockdown_air: pose([0, 0.4], -1.15, [-0.1, 0.75], [-0.45, 0.5], [0.3, 0.42], [0.22, 0.26], -0.3),
  knockdown_ground: pose([0, 0.07], -1.52, [-0.25, 0.04], [-0.5, 0.05], [0.5, 0.03], [0.42, 0.04]),
};

const lerp = (a, b, t) => a + (b - a) * t;
const mix2 = (a, b, t) => [lerp(a[0], b[0], t), lerp(a[1], b[1], t)];
function blend(a, b, t) {
  return {
    hip: mix2(a.hip, b.hip, t),
    lean: lerp(a.lean, b.lean, t),
    tilt: lerp(a.tilt, b.tilt, t),
    hF: mix2(a.hF, b.hF, t),
    hB: mix2(a.hB, b.hB, t),
    fF: mix2(a.fF, b.fF, t),
    fB: mix2(a.fB, b.fB, t),
  };
}
const ease = (t) => t * t * (3 - 2 * t);

function shoulder(p) {
  return [p.hip[0] + BUILD.torso * Math.sin(p.lean), p.hip[1] + BUILD.torso * Math.cos(p.lean)];
}

// Slides the hips forward until the named limb can touch its target.
function reachWith(p, limb) {
  const root = limb[0] === 'h' ? shoulder(p) : p.hip;
  const len = (limb[0] === 'h' ? ARM : LEG) * 0.98;
  const [dx, dy] = [p[limb][0] - root[0], p[limb][1] - root[1]];
  if (Math.hypot(dx, dy) <= len || Math.abs(dy) >= len) return p;
  const slide = dx - Math.sqrt(len * len - dy * dy);
  return { ...p, hip: [p.hip[0] + slide, p.hip[1]], fF: [p.fF === p[limb] ? p.fF[0] : p.fF[0] + slide * 0.7, p.fF[1]] };
}

// The wind-up and the strike for each move. `t` is the far edge of the hit
// area: t.x forward, t.lo and t.hi its vertical band.
function attackPoses(move, t) {
  const mid = [t.x, (t.lo + t.hi) / 2];
  switch (move) {
    case 'light':
      return [
        pose([0, 0.47], 0.1, [0.1, 0.74], [0.12, 0.7], [0.15, 0], [-0.15, 0]),
        reachWith(pose([0.04, 0.47], 0.24, mid, [0.08, 0.7], [0.18, 0], [-0.15, 0]), 'hF'),
      ];
    case 'heavy':
      return [
        pose([-0.05, 0.45], -0.12, [0.2, 0.72], [-0.2, 0.7], [0.14, 0], [-0.17, 0]),
        reachWith(pose([0.1, 0.44], 0.5, [0.02, 0.6], mid, [0.24, 0], [-0.2, 0]), 'hB'),
      ];
    case 'low_kick':
      return [
        pose([-0.04, 0.3], 0.15, [0.16, 0.5], [0.06, 0.46], [0.08, 0.1], [-0.14, 0]),
        reachWith(pose([-0.02, 0.3], -0.25, [0.12, 0.52], [-0.16, 0.42], mid, [-0.12, 0]), 'fF'),
      ];
    case 'overhead':
      return [
        pose([-0.02, 0.48], -0.18, [0.18, 0.72], [-0.06, 1.12], [0.14, 0], [-0.16, 0], -0.1),
        reachWith(pose([0.08, 0.44], 0.45, [0.04, 0.58], [t.x, lerp(t.lo, t.hi, 0.75)], [0.22, 0], [-0.18, 0]), 'hB'),
      ];
    case 'throw':
      return [
        pose([0, 0.44], 0.2, [0.14, 0.62], [0.1, 0.54], [0.15, 0], [-0.15, 0]),
        reachWith(pose([0.06, 0.44], 0.35, [t.x, 0.7], [t.x, 0.52], [0.2, 0], [-0.15, 0]), 'hF'),
      ];
    case 'special':
      if (t.x < 0.5) {
        // A shooter: draw the rear arm back, then thrust the lead hand out.
        return [
          pose([-0.04, 0.46], -0.1, [0.1, 0.66], [-0.22, 0.62], [0.15, 0], [-0.16, 0]),
          pose([0.03, 0.46], 0.2, mid, [-0.14, 0.6], [0.19, 0], [-0.16, 0]),
        ];
      }
      return [
        pose([-0.08, 0.34], 0.35, [0.04, 0.5], [-0.18, 0.5], [0.14, 0], [-0.2, 0]),
        reachWith(pose([0.18, 0.4], 0.75, mid, [-0.2, 0.52], [0.32, 0], [-0.3, 0]), 'hF'),
      ];
    default: // air_kick
      return [
        pose([0, 0.46], -0.05, [0.18, 0.72], [-0.12, 0.74], [0.12, 0.2], [-0.08, 0.16]),
        reachWith(pose([0, 0.46], -0.4, [0.1, 0.8], [-0.25, 0.7], mid, [-0.1, 0.24]), 'fF'),
      ];
  }
}

// The pose for a state.
//   info.tick      match frame, for cycles
//   info.phase     'startup' | 'active' | 'recovery' for attacks
//   info.progress  0..1 through the phase or state
//   info.target    { x, lo, hi } for attacks
//   info.airborne
export function poseFor(state, info) {
  const p = info.progress || 0;
  if (info.phase) {
    const [windup, strike] = attackPoses(state, info.target);
    const rest = info.airborne ? POSES.jump_fall : state === 'low_kick' ? CROUCH : STANCE;
    if (info.phase === 'active') return strike;
    if (info.phase === 'startup') {
      // Wind up for the first part, then snap out to the strike.
      return p < 0.65 ? blend(rest, windup, ease(p / 0.65)) : blend(windup, strike, ease((p - 0.65) / 0.35) * 0.8);
    }
    return blend(strike, rest, ease(p));
  }
  if (state === 'walk_forward' || state === 'walk_back') {
    const a = (info.tick / 60) * 2 * Math.PI * 2.2 * (state === 'walk_back' ? -1 : 1);
    const step = (phase) => [0.15 * Math.cos(phase), Math.max(0, 0.06 * Math.sin(phase))];
    const front = step(a);
    const back = step(a + Math.PI);
    return {
      ...STANCE,
      hip: [0, 0.47 + 0.008 * Math.cos(2 * a)],
      fF: [front[0] + 0.02, front[1]],
      fB: [back[0] - 0.02, back[1]],
    };
  }
  if (state === 'idle') {
    const bob = 0.006 * Math.sin((info.tick / 60) * 2 * Math.PI * 1.2);
    return { ...STANCE, hip: [0, 0.47 + bob], hF: [0.22, 0.74 + bob * 2], hB: [0.12, 0.68 + bob * 2] };
  }
  if (state === 'knockdown_ground') {
    // Lies flat, then gets up over the last part of the knockdown.
    return p < 0.7 ? POSES.knockdown_ground : blend(POSES.knockdown_ground, CROUCH, ease((p - 0.7) / 0.3));
  }
  if (state === 'hitstun') return blend(POSES.hitstun, STANCE, ease(Math.max(0, (p - 0.5) / 0.5)) * 0.6);
  if (state === 'blockstun_high') return { ...POSES.block_high, hip: [-0.06, 0.45], lean: -0.14 };
  if (state === 'blockstun_low') return { ...POSES.block_low, hip: [-0.06, 0.27] };
  return POSES[state] || STANCE;
}

// Two-bone inverse kinematics: where the elbow or knee goes.
function joint(root, tip, l1, l2, bend) {
  const dx = tip[0] - root[0];
  const dy = tip[1] - root[1];
  const d = Math.max(Math.abs(l1 - l2) + 1e-4, Math.min(l1 + l2 - 1e-4, Math.hypot(dx, dy) || 1e-4));
  const base = Math.atan2(dy, dx);
  const a = Math.acos((l1 * l1 + d * d - l2 * l2) / (2 * l1 * d));
  const mid = [root[0] + l1 * Math.cos(base + bend * a), root[1] + l1 * Math.sin(base + bend * a)];
  // If the target is out of reach the limb is straight and stops short.
  const end = [root[0] + d * Math.cos(base), root[1] + d * Math.sin(base)];
  return [mid, Math.hypot(dx, dy) > l1 + l2 ? end : tip];
}

function shade(hex, amount) {
  // amount < 0 darkens towards black, > 0 lightens towards white.
  const n = parseInt(hex.slice(1), 16);
  const to = amount < 0 ? 0 : 255;
  const k = Math.abs(amount);
  const ch = (v) => Math.round(v + (to - v) * k);
  return `rgb(${ch(n >> 16)}, ${ch((n >> 8) & 255)}, ${ch(n & 255)})`;
}

const INK = '#07080b';
const OUTLINE = 0.016;

function limb(ctx, points, width, color) {
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  for (const [w, c] of [[width + OUTLINE * 2, INK], [width, color]]) {
    ctx.strokeStyle = c;
    ctx.lineWidth = w;
    ctx.beginPath();
    ctx.moveTo(points[0][0], points[0][1]);
    for (const pt of points.slice(1)) ctx.lineTo(pt[0], pt[1]);
    ctx.stroke();
  }
}

function blob(ctx, at, rx, ry, color, angle = 0) {
  ctx.beginPath();
  ctx.ellipse(at[0], at[1], rx, ry, angle, 0, Math.PI * 2);
  ctx.fillStyle = color;
  ctx.fill();
  ctx.lineWidth = OUTLINE;
  ctx.strokeStyle = INK;
  ctx.stroke();
}

// Draws the figure with its feet at (x, feetY) on screen.
//   standPx: standing height in pixels. facing: +1 or -1.
//   look: { color, flash, character } where flash (0..1) whitens the figure
//   on a hit and character picks how bulky it is drawn.
export function drawRig(ctx, p, x, feetY, standPx, facing, look) {
  const body = look.flash ? shade(look.color, look.flash) : look.color;
  const far = shade(look.color, -0.42);
  const trim = look.flash ? '#ffffff' : '#f3ecdc';
  const k = BULK[look.character] || 1;
  const sh = shoulder(p);
  const headAngle = p.lean + p.tilt;
  const headAt = [
    sh[0] + (BUILD.neck + BUILD.head) * Math.sin(headAngle),
    sh[1] + (BUILD.neck + BUILD.head) * Math.cos(headAngle),
  ];
  const [elbowF, handF] = joint(sh, p.hF, BUILD.upperArm, BUILD.foreArm, -1);
  const [elbowB, handB] = joint(sh, p.hB, BUILD.upperArm, BUILD.foreArm, -1);
  const ankle = (foot) => [foot[0], foot[1] + 0.035];
  const [kneeF, footF] = joint(p.hip, ankle(p.fF), BUILD.thigh, BUILD.shin, 1);
  const [kneeB, footB] = joint(p.hip, ankle(p.fB), BUILD.thigh, BUILD.shin, 1);

  ctx.save();
  ctx.translate(x, feetY);
  ctx.scale(facing * standPx, -standPx);

  const boot = (foot, color) => blob(ctx, [foot[0] + 0.025, foot[1] - 0.008], 0.06, 0.03, color);
  // Rear arm and leg first, in a darker shade, so depth reads.
  limb(ctx, [sh, elbowB, handB], 0.062 * k, far);
  blob(ctx, handB, 0.043 * k, 0.043 * k, shade('#f3ecdc', -0.25));
  limb(ctx, [p.hip, kneeB, footB], 0.082 * k, far);
  boot(footB, shade('#f3ecdc', -0.3));

  // Torso, with a belt at the hips.
  limb(ctx, [p.hip, sh], 0.17 * k, body);
  const beltDir = [Math.cos(p.lean), -Math.sin(p.lean)];
  const beltAt = [p.hip[0] + 0.03 * Math.sin(p.lean), p.hip[1] + 0.03 * Math.cos(p.lean)];
  ctx.strokeStyle = INK;
  ctx.lineWidth = 0.035;
  ctx.lineCap = 'butt';
  ctx.beginPath();
  ctx.moveTo(beltAt[0] - beltDir[0] * 0.085 * k, beltAt[1] - beltDir[1] * 0.085 * k);
  ctx.lineTo(beltAt[0] + beltDir[0] * 0.085 * k, beltAt[1] + beltDir[1] * 0.085 * k);
  ctx.stroke();

  // Head, with a headband whose tail trails behind.
  blob(ctx, headAt, BUILD.head, BUILD.head, trim);
  const bandUp = [Math.sin(headAngle), Math.cos(headAngle)];
  const bandAcross = [Math.cos(headAngle), -Math.sin(headAngle)];
  const band = [headAt[0] + bandUp[0] * 0.03, headAt[1] + bandUp[1] * 0.03];
  ctx.strokeStyle = body;
  ctx.lineWidth = 0.034;
  ctx.beginPath();
  ctx.moveTo(band[0] - bandAcross[0] * 0.078, band[1] - bandAcross[1] * 0.078);
  ctx.lineTo(band[0] + bandAcross[0] * 0.078, band[1] + bandAcross[1] * 0.078);
  ctx.stroke();
  const knot = [band[0] - bandAcross[0] * 0.08, band[1] - bandAcross[1] * 0.08];
  const sway = 0.02 * Math.sin((look.tick || 0) / 7);
  ctx.lineCap = 'round';
  ctx.lineWidth = 0.022;
  ctx.beginPath();
  ctx.moveTo(knot[0], knot[1]);
  ctx.quadraticCurveTo(knot[0] - 0.08, knot[1] + 0.02 + sway, knot[0] - 0.15, knot[1] - 0.05 - sway);
  ctx.stroke();
  // An eye, so the facing is clear.
  ctx.fillStyle = INK;
  ctx.beginPath();
  ctx.ellipse(
    headAt[0] + bandAcross[0] * 0.045 - bandUp[0] * 0.012, headAt[1] + bandAcross[1] * 0.045 - bandUp[1] * 0.012,
    0.014, 0.02, 0, 0, Math.PI * 2,
  );
  ctx.fill();

  // Lead leg and arm on top.
  limb(ctx, [p.hip, kneeF, footF], 0.086 * k, body);
  boot(footF, trim);
  limb(ctx, [sh, elbowF, handF], 0.066 * k, body);
  blob(ctx, handF, 0.046 * k, 0.046 * k, trim);
  ctx.restore();
}
