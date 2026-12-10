//! What a model sees. An `Observation` is a snapshot from one fighter's
//! point of view; `to_text` is the compact form that goes into the prompt.
//! Everything is relative to the viewer, so the same model works from
//! either side of the stage.

use crate::action::Action;
use crate::character::{CharacterDef, MoveId};
use crate::sim::{Fight, Stance, Status, FPS, STAGE_W};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovePhase {
    /// Frames until the move can hit.
    Startup(u16),
    Active,
    /// Frames until the fighter can act again.
    Recovery(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeenState {
    Free,
    Attack { mv: MoveId, phase: MovePhase },
    Hitstun(u16),
    Blockstun(u16),
    Knockdown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenFighter {
    pub hp: i32,
    pub state: SeenState,
    pub airborne: bool,
    /// Height of the feet above the floor.
    pub height: i32,
    pub rising: bool,
    pub crouching: bool,
    pub blocking: Option<Stance>,
    pub walking: i32,
    /// Free space between this fighter's back and the wall behind it.
    pub wall_behind: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub frame: u32,
    pub round: u8,
    pub your_wins: u8,
    pub opp_wins: u8,
    pub time_left_s: u32,
    pub you: SeenFighter,
    pub opp: SeenFighter,
    /// Distance between the two fighters' nearest edges. A move connects
    /// when this is at most the move's range.
    pub gap: i32,
    /// The viewer's most recent actions, oldest first.
    pub your_last_actions: Vec<Action>,
}

fn see(fight: &Fight, i: usize) -> SeenFighter {
    let f = &fight.fighters[i];
    let c = fight.chars[i];
    let state = match f.status {
        Status::Free => SeenState::Free,
        Status::Attack { mv, t, .. } => {
            let m = c.mv(mv);
            let phase = if t < m.startup {
                MovePhase::Startup(m.startup - t)
            } else if t < m.startup + m.active {
                MovePhase::Active
            } else {
                MovePhase::Recovery(m.total() - t)
            };
            SeenState::Attack { mv, phase }
        }
        Status::Hitstun(n) => SeenState::Hitstun(n),
        Status::Blockstun(n) => SeenState::Blockstun(n),
        Status::Knockdown(_) => SeenState::Knockdown,
    };
    let wall_behind = if f.facing > 0 {
        f.x - c.half_width
    } else {
        STAGE_W - c.half_width - f.x
    };
    SeenFighter {
        hp: f.hp,
        state,
        airborne: f.airborne,
        height: f.y,
        rising: f.vy > 0,
        crouching: f.crouching,
        blocking: f.guard,
        walking: f.walking,
        wall_behind: wall_behind.max(0),
    }
}

pub fn observe(fight: &Fight, who: usize, last_actions: &[Action]) -> Observation {
    Observation {
        frame: fight.frame,
        round: fight.round,
        your_wins: fight.wins[who],
        opp_wins: fight.wins[1 - who],
        time_left_s: fight.time_left_frames().div_ceil(FPS),
        you: see(fight, who),
        opp: see(fight, 1 - who),
        gap: fight.gap(),
        your_last_actions: last_actions.to_vec(),
    }
}

impl SeenFighter {
    fn describe(&self) -> String {
        let place = if self.airborne {
            format!("air h{} {}", self.height, if self.rising { "rising" } else { "falling" })
        } else {
            "ground".to_string()
        };
        let doing = match self.state {
            SeenState::Free => {
                if self.airborne {
                    "jumping".to_string()
                } else if let Some(s) = self.blocking {
                    match s {
                        Stance::High => "block_high".to_string(),
                        Stance::Low => "block_low".to_string(),
                    }
                } else if self.crouching {
                    "crouch".to_string()
                } else if self.walking > 0 {
                    "walk_forward".to_string()
                } else if self.walking < 0 {
                    "walk_back".to_string()
                } else {
                    "idle".to_string()
                }
            }
            SeenState::Attack { mv, phase } => match phase {
                MovePhase::Startup(n) => format!("attack {}, hits in {}f", mv.name(), n),
                MovePhase::Active => format!("attack {}, hitting now", mv.name()),
                MovePhase::Recovery(n) => format!("attack {}, recovering {}f", mv.name(), n),
            },
            SeenState::Hitstun(n) => format!("hitstun {}f", n),
            SeenState::Blockstun(n) => format!("blockstun {}f", n),
            SeenState::Knockdown => "knocked down".to_string(),
        };
        format!("hp {} | {} | {}", self.hp, place, doing)
    }
}

impl Observation {
    /// The per-decision text a model reads. Static facts (the move list)
    /// belong in the system prompt; see [`rules_text`].
    pub fn to_text(&self) -> String {
        let mut s = format!(
            "frame {} | round {} | score {}-{} | time {}s\nyou: {}\nopp: {}\ngap {} | wall behind you {} | wall behind opp {}",
            self.frame,
            self.round,
            self.your_wins,
            self.opp_wins,
            self.time_left_s,
            self.you.describe(),
            self.opp.describe(),
            self.gap,
            self.you.wall_behind,
            self.opp.wall_behind,
        );
        if !self.your_last_actions.is_empty() {
            let names: Vec<&str> = self.your_last_actions.iter().map(|a| a.name()).collect();
            s.push_str(&format!("\nyour last actions: {}", names.join(", ")));
        }
        s
    }
}

/// The game rules and a character's move table, as text for a system prompt.
pub fn rules_text(c: &CharacterDef, base_latency: u32, frames_per_token: u32) -> String {
    let mut s = String::new();
    s.push_str("You control a fighter in a 2D fighting game running at 60 frames per second (f = frames).\n");
    s.push_str("First to win 2 rounds wins. A round ends on a knockout or when the timer runs out (higher hp wins).\n");
    s.push_str(&format!(
        "The game never waits for you. Your action takes effect {} frames after you see the state, plus {} frames for every token you write. Think only when it is worth the delay.\n",
        base_latency, frames_per_token
    ));
    s.push_str("An attack connects when the gap is at most its range. Blocking is not automatic: choose block_high or block_low.\n");
    s.push_str(&format!(
        "Movement per frame: walk_forward {}, walk_back {}. A jump lasts about {} frames; jump_forward and jump_back travel about {}.\n",
        c.walk_fwd,
        c.walk_back,
        2 * c.jump_vy / c.gravity,
        c.jump_vx * (2 * c.jump_vy / c.gravity)
    ));
    s.push_str("\nMoves (startup = frames before it can hit, recovery = frames stuck afterwards):\n");
    for id in MoveId::ALL {
        let m = c.mv(id);
        let name = if id == MoveId::AirKick { "any attack while airborne" } else { id.name() };
        s.push_str(&format!(
            "- {}: damage {}, range {}, startup {}f, recovery {}f, {}{}\n",
            name,
            m.damage,
            m.range,
            m.startup,
            m.active + m.recovery,
            m.guard.describe(),
            if m.knockdown { ", knocks down" } else { "" },
        ));
    }
    s.push_str("- throw only works on a standing or attacking opponent on the ground, not one who is airborne or stunned.\n");
    s.push_str("- low_kick misses an airborne opponent. A knocked-down opponent cannot be hit.\n");
    let names: Vec<&str> = Action::ALL.iter().map(|a| a.name()).collect();
    s.push_str(&format!("\nActions: {}\n", names.join(", ")));
    s.push_str("Movement and blocks are held until your next action. Attacks and jumps happen once, as soon as your fighter is able to act.\n");
    s
}
