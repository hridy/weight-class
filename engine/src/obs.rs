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

/// A shot in flight, measured against the fighter it is flying at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeenProjectile {
    /// Distance from the front of the shot to the target's near edge.
    pub gap: i32,
    /// Frames until it reaches the target.
    pub eta: u32,
    /// True once it has flown past the target (for example under a jump).
    pub passed: bool,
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
    /// The viewer's own shot, if one is in flight.
    pub your_projectile: Option<SeenProjectile>,
    /// The opponent's shot, if one is in flight.
    pub opp_projectile: Option<SeenProjectile>,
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

fn see_projectile(fight: &Fight, owner: usize) -> Option<SeenProjectile> {
    let p = fight.projectiles[owner]?;
    let pd = fight.chars[owner].projectile?;
    let target = 1 - owner;
    let widths = pd.half_width + fight.chars[target].half_width;
    let ahead = (fight.fighters[target].x - p.x) * p.vx.signum();
    let gap = (ahead - widths).max(0);
    Some(SeenProjectile { gap, eta: (gap as u32).div_ceil(pd.speed.max(1) as u32), passed: ahead < -widths })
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
        your_projectile: see_projectile(fight, who),
        opp_projectile: see_projectile(fight, 1 - who),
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
        // Shot lines appear only while a shot is in flight.
        if let Some(p) = self.opp_projectile {
            if p.passed {
                s.push_str("\nopp shot: passed you");
            } else {
                s.push_str(&format!("\nopp shot: gap {}, reaches you in {}f", p.gap, p.eta));
            }
        }
        if let Some(p) = self.your_projectile {
            if p.passed {
                s.push_str("\nyour shot: passed opp");
            } else {
                s.push_str(&format!("\nyour shot: gap {}, reaches opp in {}f", p.gap, p.eta));
            }
        }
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
    s.push_str(&move_table(c));
    s.push_str("- throw only works on a standing or attacking opponent on the ground, not one who is airborne or stunned.\n");
    s.push_str("- low_kick misses an airborne opponent. A knocked-down opponent cannot be hit.\n");
    let names: Vec<&str> = Action::ALL.iter().map(|a| a.name()).collect();
    s.push_str(&format!("\nActions: {}\n", names.join(", ")));
    s.push_str("Movement and blocks are held until your next action. Attacks and jumps happen once, as soon as your fighter is able to act.\n");
    s
}

fn move_table(c: &CharacterDef) -> String {
    let mut s = String::new();
    for id in MoveId::ALL {
        let m = c.mv(id);
        if let (MoveId::Special, Some(p)) = (id, c.projectile) {
            s.push_str(&format!(
                "- special: fires a shot that flies {} per frame for up to {}. damage {}, startup {}f, recovery {}f, blocked by either block. It can be jumped over. One shot at a time.\n",
                p.speed,
                p.speed * p.lifetime as i32,
                p.damage,
                m.startup,
                m.active + m.recovery,
            ));
            continue;
        }
        let name = if id == MoveId::AirKick { "any attack while airborne" } else { id.name() };
        let lunge = if m.advance != 0 { format!(" (lunges, reaching up to {})", m.reach()) } else { String::new() };
        s.push_str(&format!(
            "- {}: damage {}, range {}{}, startup {}f, recovery {}f, {}{}\n",
            name,
            m.damage,
            m.range,
            if c.name == "brawler" { String::new() } else { lunge },
            m.startup,
            m.active + m.recovery,
            m.guard.describe(),
            if m.knockdown { ", knocks down" } else { "" },
        ));
    }
    s
}

/// [`rules_text`] for a fighter, plus the opponent's move table when the
/// opponent is a different character.
pub fn rules_text_vs(c: &CharacterDef, opp: &CharacterDef, base_latency: u32, frames_per_token: u32) -> String {
    let mut s = rules_text(c, base_latency, frames_per_token);
    if c.name != opp.name {
        s.push_str(&format!(
            "\nYou are the {} ({} hp). Your opponent is the {} ({} hp, walk_forward {}, walk_back {}). Its moves:\n",
            c.name, c.max_hp, opp.name, opp.max_hp, opp.walk_fwd, opp.walk_back
        ));
        s.push_str(&move_table(opp));
    }
    s
}
