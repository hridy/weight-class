//! A thin WebAssembly interface over the engine, for the replay viewer.
//!
//! No wasm-bindgen and no dependencies beyond the engine: the page talks to
//! these functions with plain integers. Text (character and action names)
//! goes in through a small shared byte buffer, and the state of the fight
//! comes back as a flat array of 32-bit integers that the page reads
//! straight out of the module's memory.
//!
//! The layout of that array is documented on [`HEADER`] and [`FIGHTER`];
//! `viewer/replay.js` mirrors it.

use std::cell::UnsafeCell;

use weight_class_engine::character::{character_by_name, CharacterDef, MoveId};
use weight_class_engine::sim::{Fight, FightConfig, Phase, Stance, Status, STAGE_W};
use weight_class_engine::Action;

/// Header fields, in order:
/// frame, round, round_frame, wins0, wins1, phase (0 playing, 1 intermission,
/// 2 over), intermission frames left, winner (-2 not over, -1 draw, else the
/// fighter index), time left in frames, gap, stage width.
pub const HEADER: usize = 11;

/// Per-fighter fields, in order:
/// x, y, vx, vy, facing, hp, max_hp,
/// status (0 free, 1 attack, 2 hitstun, 3 blockstun, 4 knockdown),
/// status frames left (attack: frames until the move ends),
/// move index (-1 when not attacking), attack phase (0 startup, 1 active,
/// 2 recovery, -1 none), frames left in that phase, has_hit,
/// airborne, crouching, guard (0 none, 1 high, 2 low), walking, land_lag,
/// intent (action index), intent_pending,
/// half_width, body height right now,
/// hitbox reach, hitbox y_lo, hitbox y_hi (zero when not attacking, and for
/// a move that fires a projectile, which has no hit area of its own),
/// shoots (1 while performing a move that fires a projectile).
pub const FIGHTER: usize = 26;

/// Per-projectile fields, one block per owner, after the two fighters:
/// alive, x (centre), vx, frames left, half_width, y_lo, y_hi (heights above
/// the floor).
pub const PROJECTILE: usize = 7;

const STATE_LEN: usize = HEADER + 2 * FIGHTER + 2 * PROJECTILE;
const TEXT_LEN: usize = 256;

struct Shared {
    fight: Option<Fight>,
    state: [i32; STATE_LEN],
    text: [u8; TEXT_LEN],
}

/// WebAssembly here is single-threaded, and the page never re-enters a call.
struct Cell(UnsafeCell<Shared>);
unsafe impl Sync for Cell {}

static SHARED: Cell = Cell(UnsafeCell::new(Shared { fight: None, state: [0; STATE_LEN], text: [0; TEXT_LEN] }));

fn shared() -> &'static mut Shared {
    unsafe { &mut *SHARED.0.get() }
}

fn text(start: usize, len: usize) -> Option<&'static str> {
    let s = shared();
    let end = start.checked_add(len)?;
    std::str::from_utf8(s.text.get(start..end)?).ok()
}

/// Where the page writes names before calling `wc_new` or `wc_action_index`.
#[unsafe(no_mangle)]
pub extern "C" fn wc_text_ptr() -> *mut u8 {
    shared().text.as_mut_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn wc_text_len() -> u32 {
    TEXT_LEN as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn wc_state_ptr() -> *const i32 {
    shared().state.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn wc_state_len() -> u32 {
    STATE_LEN as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn wc_header_len() -> u32 {
    HEADER as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn wc_fighter_len() -> u32 {
    FIGHTER as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn wc_projectile_len() -> u32 {
    PROJECTILE as u32
}

/// The index of the action whose name is the first `len` bytes of the text
/// buffer, or -1 if there is no such action.
#[unsafe(no_mangle)]
pub extern "C" fn wc_action_index(len: u32) -> i32 {
    let Some(name) = text(0, len as usize) else { return -1 };
    match Action::from_name(name) {
        Some(a) => Action::ALL.iter().position(|x| *x == a).map_or(-1, |i| i as i32),
        None => -1,
    }
}

/// Start a fight. The two character names sit back to back at the start of
/// the text buffer (`len0` bytes, then `len1` bytes). Returns 1 on success
/// and 0 if a character is unknown or a number is out of range.
#[unsafe(no_mangle)]
pub extern "C" fn wc_new(
    round_frames: u32,
    rounds_to_win: u32,
    max_rounds: u32,
    intermission_frames: u32,
    start_offset: i32,
    len0: u32,
    len1: u32,
) -> i32 {
    let chars = (|| -> Option<[&'static CharacterDef; 2]> {
        let a = character_by_name(text(0, len0 as usize)?)?;
        let b = character_by_name(text(len0 as usize, len1 as usize)?)?;
        Some([a, b])
    })();
    let (Some(chars), Ok(rounds_to_win), Ok(max_rounds)) =
        (chars, u8::try_from(rounds_to_win), u8::try_from(max_rounds))
    else {
        return 0;
    };
    let cfg = FightConfig { round_frames, rounds_to_win, max_rounds, intermission_frames, start_offset };
    let s = shared();
    s.fight = Some(Fight::new(cfg, chars));
    write_state();
    1
}

fn action(i: i32) -> Option<Action> {
    usize::try_from(i).ok().and_then(|i| Action::ALL.get(i).copied())
}

/// Advance one frame. `a0` and `a1` are action indexes for the two
/// fighters, or -1 for "no new input this frame". Returns the number of
/// events the frame produced.
#[unsafe(no_mangle)]
pub extern "C" fn wc_step(a0: i32, a1: i32) -> u32 {
    let Some(fight) = shared().fight.as_mut() else { return 0 };
    let n = fight.step([action(a0), action(a1)]).len() as u32;
    write_state();
    n
}

/// The engine's state fingerprint, in two halves (a 64-bit value does not
/// fit a JavaScript number).
#[unsafe(no_mangle)]
pub extern "C" fn wc_hash_hi() -> u32 {
    shared().fight.as_ref().map_or(0, |f| (f.state_hash() >> 32) as u32)
}

#[unsafe(no_mangle)]
pub extern "C" fn wc_hash_lo() -> u32 {
    shared().fight.as_ref().map_or(0, |f| f.state_hash() as u32)
}

fn write_state() {
    let s = shared();
    let Some(fight) = s.fight.as_ref() else { return };
    let out = &mut s.state;
    let (phase, left) = match fight.phase {
        Phase::Playing => (0, 0),
        Phase::Intermission(n) => (1, n as i32),
        Phase::Over => (2, 0),
    };
    let winner = match fight.winner {
        None => -2,
        Some(None) => -1,
        Some(Some(w)) => w as i32,
    };
    let header: [i32; HEADER] = [
        fight.frame as i32,
        fight.round as i32,
        fight.round_frame as i32,
        fight.wins[0] as i32,
        fight.wins[1] as i32,
        phase,
        left,
        winner,
        fight.time_left_frames() as i32,
        fight.gap(),
        STAGE_W,
    ];
    out[..HEADER].copy_from_slice(&header);

    for i in 0..2 {
        let f = &fight.fighters[i];
        let c = fight.chars[i];
        let mut status_left = 0;
        let mut mv_index = -1;
        let mut attack_phase = -1;
        let mut phase_left = 0;
        let mut has_hit = 0;
        let mut hitbox = [0, 0, 0];
        let mut shoots = 0;
        let status = match f.status {
            Status::Free => 0,
            Status::Attack { mv, t, has_hit: h } => {
                let m = c.mv(mv);
                status_left = (m.total() - t) as i32;
                mv_index = mv as i32;
                has_hit = h as i32;
                if t < m.startup {
                    attack_phase = 0;
                    phase_left = (m.startup - t) as i32;
                } else if t < m.startup + m.active {
                    attack_phase = 1;
                    phase_left = (m.startup + m.active - t) as i32;
                } else {
                    attack_phase = 2;
                    phase_left = (m.total() - t) as i32;
                }
                if mv == MoveId::Special && c.projectile.is_some() {
                    shoots = 1;
                } else {
                    hitbox = [m.range, m.y_lo, m.y_hi];
                }
                1
            }
            Status::Hitstun(n) => {
                status_left = n as i32;
                2
            }
            Status::Blockstun(n) => {
                status_left = n as i32;
                3
            }
            Status::Knockdown(n) => {
                status_left = n as i32;
                4
            }
        };
        let guard = match f.guard {
            None => 0,
            Some(Stance::High) => 1,
            Some(Stance::Low) => 2,
        };
        let intent = Action::ALL.iter().position(|a| *a == f.intent).unwrap_or(0) as i32;
        let fields: [i32; FIGHTER] = [
            f.x,
            f.y,
            f.vx,
            f.vy,
            f.facing,
            f.hp,
            c.max_hp,
            status,
            status_left,
            mv_index,
            attack_phase,
            phase_left,
            has_hit,
            f.airborne as i32,
            f.crouching as i32,
            guard,
            f.walking,
            f.land_lag as i32,
            intent,
            f.intent_pending as i32,
            c.half_width,
            if f.crouching { c.crouch_h } else { c.stand_h },
            hitbox[0],
            hitbox[1],
            hitbox[2],
            shoots,
        ];
        let at = HEADER + i * FIGHTER;
        out[at..at + FIGHTER].copy_from_slice(&fields);
    }

    for owner in 0..2 {
        let at = HEADER + 2 * FIGHTER + owner * PROJECTILE;
        let fields: [i32; PROJECTILE] = match (fight.projectiles[owner], fight.chars[owner].projectile) {
            (Some(p), Some(def)) => [1, p.x, p.vx, p.ttl as i32, def.half_width, def.y_lo, def.y_hi],
            _ => [0; PROJECTILE],
        };
        out[at..at + PROJECTILE].copy_from_slice(&fields);
    }
}
