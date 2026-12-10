//! The fight itself. `Fight::step` advances exactly one frame and never
//! waits for anyone; controllers feed it actions on whatever frame their
//! decision lands (see `runner` for the token clock that sets that frame).

use crate::action::Action;
use crate::character::{CharacterDef, Guard, MoveDef, MoveId};

pub const STAGE_W: i32 = 10_000;
pub const FPS: u32 = 60;
/// Frames a knocked-down fighter stays on the floor (and cannot be hit).
pub const KNOCKDOWN_FRAMES: u16 = 40;
/// Below this height two fighters cannot pass through each other.
const BODY_BLOCK_HEIGHT: i32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Able to act.
    Free,
    Attack { mv: MoveId, t: u16, has_hit: bool },
    Hitstun(u16),
    Blockstun(u16),
    /// Counts down only once the fighter is on the ground.
    Knockdown(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stance {
    High,
    Low,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fighter {
    pub x: i32,
    pub y: i32,
    pub vx: i32,
    pub vy: i32,
    /// Knockback speed, decays each frame.
    pub kb: i32,
    /// +1 facing right, -1 facing left.
    pub facing: i32,
    pub hp: i32,
    pub status: Status,
    pub airborne: bool,
    pub crouching: bool,
    pub guard: Option<Stance>,
    /// The action currently held.
    pub intent: Action,
    /// True while a one-shot intent (attack or jump) has not fired yet.
    pub intent_pending: bool,
    pub air_attack_used: bool,
    pub land_lag: u16,
    /// +1 walking forward, -1 walking back, 0 otherwise. Display only.
    pub walking: i32,
}

impl Fighter {
    fn fresh(x: i32, facing: i32, hp: i32) -> Fighter {
        Fighter {
            x,
            y: 0,
            vx: 0,
            vy: 0,
            kb: 0,
            facing,
            hp,
            status: Status::Free,
            airborne: false,
            crouching: false,
            guard: None,
            intent: Action::Idle,
            intent_pending: false,
            air_attack_used: false,
            land_lag: 0,
            walking: 0,
        }
    }
}

/// A shot in flight. Its size and damage come from the owner's
/// `CharacterDef::projectile`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Projectile {
    /// Centre.
    pub x: i32,
    /// Movement per frame; the sign is the direction of travel.
    pub vx: i32,
    /// Frames left before it fades.
    pub ttl: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FightConfig {
    /// Round length in frames.
    pub round_frames: u32,
    pub rounds_to_win: u8,
    /// Hard stop, so drawn rounds cannot make a match endless.
    pub max_rounds: u8,
    /// Pause between rounds, for the viewer.
    pub intermission_frames: u32,
    /// Distance of each fighter from the centre of the stage at round start.
    pub start_offset: i32,
}

impl Default for FightConfig {
    fn default() -> Self {
        FightConfig {
            round_frames: 60 * FPS,
            rounds_to_win: 2,
            max_rounds: 5,
            intermission_frames: 60,
            start_offset: 1500,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Playing,
    Intermission(u32),
    Over,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Hit { attacker: usize, mv: MoveId, blocked: bool, damage: i32 },
    /// `winner` is `None` for a drawn round.
    RoundEnd { round: u8, winner: Option<usize>, timeout: bool },
    MatchEnd { winner: Option<usize> },
}

#[derive(Clone, Debug)]
pub struct Fight {
    pub cfg: FightConfig,
    pub chars: [&'static CharacterDef; 2],
    pub fighters: [Fighter; 2],
    /// The shot each fighter has in flight, indexed by owner. A fighter can
    /// have one out at a time.
    pub projectiles: [Option<Projectile>; 2],
    /// Frames since the match began, including intermissions.
    pub frame: u32,
    /// Current round, starting at 1.
    pub round: u8,
    pub round_frame: u32,
    pub wins: [u8; 2],
    pub phase: Phase,
    /// Set when the match is over. `None` inside means a draw.
    pub winner: Option<Option<usize>>,
}

struct Outcome {
    mv: MoveId,
    blocked: bool,
    damage: i32,
    stun: u16,
    knockdown: bool,
    push: i32,
}

impl Fight {
    pub fn new(cfg: FightConfig, chars: [&'static CharacterDef; 2]) -> Fight {
        let fighters = Self::starting_fighters(&cfg, chars);
        Fight {
            cfg,
            chars,
            fighters,
            projectiles: [None, None],
            frame: 0,
            round: 1,
            round_frame: 0,
            wins: [0, 0],
            phase: Phase::Playing,
            winner: None,
        }
    }

    fn starting_fighters(cfg: &FightConfig, chars: [&'static CharacterDef; 2]) -> [Fighter; 2] {
        let mid = STAGE_W / 2;
        [
            Fighter::fresh(mid - cfg.start_offset, 1, chars[0].max_hp),
            Fighter::fresh(mid + cfg.start_offset, -1, chars[1].max_hp),
        ]
    }

    pub fn is_over(&self) -> bool {
        self.phase == Phase::Over
    }

    /// Distance between the two fighters' nearest edges (0 when touching).
    pub fn gap(&self) -> i32 {
        let d = (self.fighters[0].x - self.fighters[1].x).abs();
        (d - self.chars[0].half_width - self.chars[1].half_width).max(0)
    }

    pub fn time_left_frames(&self) -> u32 {
        self.cfg.round_frames.saturating_sub(self.round_frame)
    }

    /// Advance one frame. `inputs[i]` is a new action for fighter `i` that
    /// takes effect this frame, or `None` to keep holding the current one.
    pub fn step(&mut self, inputs: [Option<Action>; 2]) -> Vec<Event> {
        let mut events = Vec::new();
        match self.phase {
            Phase::Over => return events,
            Phase::Intermission(n) => {
                self.frame += 1;
                if n <= 1 {
                    self.start_round();
                } else {
                    self.phase = Phase::Intermission(n - 1);
                }
                return events;
            }
            Phase::Playing => {}
        }

        for i in 0..2 {
            if let Some(a) = inputs[i] {
                self.fighters[i].intent = a;
                self.fighters[i].intent_pending = a.is_one_shot();
            }
        }
        for i in 0..2 {
            self.act(i);
        }
        self.physics();
        self.resolve_hits(&mut events);
        self.update_facing();
        self.tick_timers();
        self.frame += 1;
        self.round_frame += 1;
        self.check_round_end(&mut events);
        events
    }

    fn act(&mut self, i: usize) {
        let c = self.chars[i];
        let f = &mut self.fighters[i];
        f.guard = None;
        f.walking = 0;
        match f.status {
            Status::Free => {
                if f.airborne {
                    if f.intent_pending && f.intent.attack().is_some() && !f.air_attack_used {
                        f.status = Status::Attack { mv: MoveId::AirKick, t: 0, has_hit: false };
                        f.air_attack_used = true;
                        f.intent_pending = false;
                    }
                    return;
                }
                f.crouching = false;
                if f.land_lag > 0 {
                    return;
                }
                match f.intent {
                    Action::Idle => {}
                    Action::WalkForward => {
                        f.x += f.facing * c.walk_fwd;
                        f.walking = 1;
                    }
                    Action::WalkBack => {
                        f.x -= f.facing * c.walk_back;
                        f.walking = -1;
                    }
                    Action::Crouch => f.crouching = true,
                    Action::BlockHigh => f.guard = Some(Stance::High),
                    Action::BlockLow => {
                        f.guard = Some(Stance::Low);
                        f.crouching = true;
                    }
                    Action::Jump | Action::JumpForward | Action::JumpBack => {
                        if f.intent_pending {
                            let dir = match f.intent {
                                Action::JumpForward => 1,
                                Action::JumpBack => -1,
                                _ => 0,
                            };
                            f.airborne = true;
                            f.vy = c.jump_vy;
                            f.vx = dir * f.facing * c.jump_vx;
                            f.air_attack_used = false;
                            f.intent_pending = false;
                        }
                    }
                    attack => {
                        if f.intent_pending {
                            if let Some(mv) = attack.attack() {
                                f.status = Status::Attack { mv, t: 0, has_hit: false };
                                f.crouching = mv == MoveId::LowKick;
                                f.intent_pending = false;
                            }
                        }
                    }
                }
            }
            Status::Blockstun(_) => {
                // The block can be switched between high and low mid-stun.
                if !f.airborne {
                    f.guard = match f.intent {
                        Action::BlockHigh => Some(Stance::High),
                        Action::BlockLow => Some(Stance::Low),
                        _ => None,
                    };
                    f.crouching = f.guard == Some(Stance::Low);
                }
            }
            Status::Attack { mv, t, .. } => {
                let m = c.mv(mv);
                if m.advance != 0 && t >= m.advance_from && t < m.startup + m.active {
                    f.x += f.facing * m.advance;
                }
                if let (MoveId::Special, Some(p)) = (mv, c.projectile) {
                    if t == m.startup && self.projectiles[i].is_none() {
                        self.projectiles[i] = Some(Projectile {
                            x: f.x + f.facing * (c.half_width + p.half_width),
                            vx: f.facing * p.speed,
                            ttl: p.lifetime,
                        });
                    }
                }
            }
            Status::Hitstun(_) | Status::Knockdown(_) => {}
        }
    }

    fn physics(&mut self) {
        for i in 0..2 {
            let g = self.chars[i].gravity;
            let f = &mut self.fighters[i];
            if f.kb != 0 {
                f.x += f.kb;
                f.kb = f.kb * 3 / 4;
            }
            if f.airborne {
                f.x += f.vx;
                f.y += f.vy;
                f.vy -= g;
                if f.y <= 0 {
                    f.y = 0;
                    f.vx = 0;
                    f.vy = 0;
                    f.airborne = false;
                    match f.status {
                        Status::Attack { mv: MoveId::AirKick, .. } => {
                            f.status = Status::Free;
                            f.land_lag = 4;
                        }
                        Status::Free => f.land_lag = 2,
                        _ => {}
                    }
                }
            }
        }
        self.separate_bodies();
        self.move_projectiles();
    }

    fn move_projectiles(&mut self) {
        let before = [self.projectiles[0].map(|p| p.x), self.projectiles[1].map(|p| p.x)];
        for slot in self.projectiles.iter_mut() {
            if let Some(p) = slot {
                p.x += p.vx;
                p.ttl = p.ttl.saturating_sub(1);
                if p.ttl == 0 || p.x < 0 || p.x > STAGE_W {
                    *slot = None;
                }
            }
        }
        // Two shots that meet cancel each other.
        if let ([Some(a), Some(b)], [Some(a0), Some(b0)]) = (self.projectiles, before) {
            let width = self.projectile_half_width(0) + self.projectile_half_width(1);
            let crossed = (a0 - b0).signum() != (a.x - b.x).signum();
            if (a.x - b.x).abs() <= width || crossed {
                self.projectiles = [None, None];
            }
        }
    }

    fn projectile_half_width(&self, owner: usize) -> i32 {
        self.chars[owner].projectile.map_or(0, |p| p.half_width)
    }

    /// What fighter `owner`'s shot does to the other fighter this frame.
    fn check_projectile(&self, owner: usize, p: &Projectile) -> Option<Outcome> {
        let pd = self.chars[owner].projectile?;
        let d = 1 - owner;
        let def = &self.fighters[d];
        if matches!(def.status, Status::Knockdown(_)) {
            return None;
        }
        if (p.x - def.x).abs() > pd.half_width + self.chars[d].half_width {
            return None;
        }
        let height = if def.crouching { self.chars[d].crouch_h } else { self.chars[d].stand_h };
        if !(pd.y_lo < def.y + height && def.y < pd.y_hi) {
            return None;
        }
        let can_block = !def.airborne && matches!(def.status, Status::Free | Status::Blockstun(_));
        Some(if can_block && def.guard.is_some() {
            Outcome {
                mv: MoveId::Special,
                blocked: true,
                damage: pd.chip,
                stun: pd.blockstun,
                knockdown: false,
                push: pd.pushback,
            }
        } else {
            Outcome {
                mv: MoveId::Special,
                blocked: false,
                damage: pd.damage,
                stun: pd.hitstun,
                knockdown: def.airborne,
                push: pd.pushback,
            }
        })
    }

    fn clamp_to_stage(&mut self, i: usize) {
        let hw = self.chars[i].half_width;
        let f = &mut self.fighters[i];
        f.x = f.x.clamp(hw, STAGE_W - hw);
    }

    fn separate_bodies(&mut self) {
        self.clamp_to_stage(0);
        self.clamp_to_stage(1);
        let low = |f: &Fighter| f.y < BODY_BLOCK_HEIGHT;
        if !(low(&self.fighters[0]) && low(&self.fighters[1])) {
            return;
        }
        let min_dist = self.chars[0].half_width + self.chars[1].half_width;
        let dx = self.fighters[1].x - self.fighters[0].x;
        if dx.abs() >= min_dist {
            return;
        }
        // Fighter 0 goes left on an exact overlap, so the result never
        // depends on anything but the state.
        let (left, right) = if dx >= 0 { (0, 1) } else { (1, 0) };
        let overlap = min_dist - dx.abs();
        self.fighters[left].x -= overlap / 2;
        self.fighters[right].x += overlap - overlap / 2;
        // If a wall stopped one of them, the other takes up the slack.
        self.clamp_to_stage(left);
        self.fighters[right].x = self.fighters[right].x.max(self.fighters[left].x + min_dist);
        self.clamp_to_stage(right);
        self.fighters[left].x = self.fighters[left].x.min(self.fighters[right].x - min_dist);
    }

    fn check_hit(&self, a: usize, d: usize, m: &MoveDef) -> Option<Outcome> {
        let att = &self.fighters[a];
        let def = &self.fighters[d];
        if matches!(def.status, Status::Knockdown(_)) {
            return None;
        }
        // Horizontal: the defender must be in front and within reach.
        let rel = (def.x - att.x) * att.facing;
        let gap = rel - self.chars[a].half_width - self.chars[d].half_width;
        if rel < 0 || gap > m.range {
            return None;
        }

        if m.guard == Guard::Throw {
            let throwable = !def.airborne && matches!(def.status, Status::Free | Status::Attack { .. });
            if !throwable {
                return None;
            }
            return Some(Outcome {
                mv: m.id,
                blocked: false,
                damage: m.damage,
                stun: 0,
                knockdown: true,
                push: m.pushback,
            });
        }

        // Vertical: the hitbox band must overlap the defender's body.
        let height = if def.crouching { self.chars[d].crouch_h } else { self.chars[d].stand_h };
        let (lo, hi) = (att.y + m.y_lo, att.y + m.y_hi);
        if !(lo < def.y + height && def.y < hi) {
            return None;
        }

        let can_block = !def.airborne && matches!(def.status, Status::Free | Status::Blockstun(_));
        let blocked = can_block
            && match (m.guard, def.guard) {
                (Guard::Mid, Some(_)) => true,
                (Guard::Low, Some(Stance::Low)) => true,
                (Guard::High, Some(Stance::High)) => true,
                _ => false,
            };
        Some(if blocked {
            Outcome {
                mv: m.id,
                blocked: true,
                damage: m.chip,
                stun: m.blockstun,
                knockdown: false,
                push: m.pushback,
            }
        } else {
            Outcome {
                mv: m.id,
                blocked: false,
                damage: m.damage,
                stun: m.hitstun,
                knockdown: m.knockdown || def.airborne,
                push: m.pushback,
            }
        })
    }

    fn resolve_hits(&mut self, events: &mut Vec<Event>) {
        // Work out both hits from the same snapshot so that simultaneous
        // hits trade instead of favouring fighter 0.
        let mut outcomes: [Option<Outcome>; 2] = [None, None];
        for a in 0..2 {
            let d = 1 - a;
            if let Status::Attack { mv, t, has_hit: false } = self.fighters[a].status {
                let m = self.chars[a].mv(mv);
                // A ranged character's special fires a shot and has no
                // hit of its own.
                let fires = mv == MoveId::Special && self.chars[a].projectile.is_some();
                if !fires && t >= m.startup && t < m.startup + m.active {
                    outcomes[d] = self.check_hit(a, d, m);
                }
            }
        }
        let mut struck = [false, false];
        for d in 0..2 {
            let a = 1 - d;
            let Some(o) = outcomes[d].take() else { continue };
            if let Status::Attack { mv, t, .. } = self.fighters[a].status {
                self.fighters[a].status = Status::Attack { mv, t, has_hit: true };
            }
            struck[d] = true;
            let away = self.fighters[a].facing;
            self.apply_outcome(a, o, away, events);
        }
        // Shots land after strikes. A fighter struck this frame is not also
        // hit by a shot; the shot stays and can connect on the next frame.
        for owner in 0..2 {
            let Some(p) = self.projectiles[owner] else { continue };
            if struck[1 - owner] {
                continue;
            }
            if let Some(o) = self.check_projectile(owner, &p) {
                self.projectiles[owner] = None;
                self.apply_outcome(owner, o, p.vx.signum(), events);
            }
        }
    }

    /// Apply a hit or a block to the fighter opposite `attacker`. `away`
    /// is the direction the defender is pushed.
    fn apply_outcome(&mut self, attacker: usize, o: Outcome, away: i32, events: &mut Vec<Event>) {
        let def = &mut self.fighters[1 - attacker];
        if o.blocked {
            // Chip damage cannot finish a round.
            def.hp = (def.hp - o.damage).max(1.min(def.hp));
            def.status = Status::Blockstun(o.stun);
        } else {
            def.hp -= o.damage;
            def.crouching = false;
            def.guard = None;
            if o.knockdown {
                def.status = Status::Knockdown(KNOCKDOWN_FRAMES);
                if def.airborne {
                    def.vx = away * 40;
                    def.vy = def.vy.max(80);
                }
            } else {
                def.status = Status::Hitstun(o.stun);
            }
        }
        def.kb = away * o.push;
        events.push(Event::Hit { attacker, mv: o.mv, blocked: o.blocked, damage: o.damage });
    }

    fn update_facing(&mut self) {
        for i in 0..2 {
            let ox = self.fighters[1 - i].x;
            let f = &mut self.fighters[i];
            let turnable = !f.airborne && matches!(f.status, Status::Free | Status::Blockstun(_));
            if turnable && ox != f.x {
                f.facing = if ox > f.x { 1 } else { -1 };
            }
        }
    }

    fn tick_timers(&mut self) {
        for i in 0..2 {
            let c = self.chars[i];
            let f = &mut self.fighters[i];
            if f.land_lag > 0 {
                f.land_lag -= 1;
            }
            f.status = match f.status {
                Status::Free => Status::Free,
                Status::Attack { mv, t, has_hit } => {
                    if t + 1 >= c.mv(mv).total() {
                        f.crouching = false;
                        Status::Free
                    } else {
                        Status::Attack { mv, t: t + 1, has_hit }
                    }
                }
                Status::Hitstun(n) if n <= 1 => Status::Free,
                Status::Hitstun(n) => Status::Hitstun(n - 1),
                Status::Blockstun(n) if n <= 1 => Status::Free,
                Status::Blockstun(n) => Status::Blockstun(n - 1),
                Status::Knockdown(n) if f.airborne => Status::Knockdown(n),
                Status::Knockdown(n) if n <= 1 => Status::Free,
                Status::Knockdown(n) => Status::Knockdown(n - 1),
            };
        }
    }

    fn check_round_end(&mut self, events: &mut Vec<Event>) {
        let ko = [self.fighters[0].hp <= 0, self.fighters[1].hp <= 0];
        let timeout = self.round_frame >= self.cfg.round_frames;
        if !(ko[0] || ko[1] || timeout) {
            return;
        }
        let winner = match (ko[0], ko[1]) {
            (true, true) => None,
            (true, false) => Some(1),
            (false, true) => Some(0),
            (false, false) => {
                let (a, b) = (self.fighters[0].hp, self.fighters[1].hp);
                if a > b {
                    Some(0)
                } else if b > a {
                    Some(1)
                } else {
                    None
                }
            }
        };
        if let Some(w) = winner {
            self.wins[w] += 1;
        }
        events.push(Event::RoundEnd { round: self.round, winner, timeout: !(ko[0] || ko[1]) });

        let need = self.cfg.rounds_to_win;
        let decided = self.wins[0] >= need || self.wins[1] >= need || self.round >= self.cfg.max_rounds;
        if decided {
            let w = if self.wins[0] > self.wins[1] {
                Some(0)
            } else if self.wins[1] > self.wins[0] {
                Some(1)
            } else {
                None
            };
            self.winner = Some(w);
            self.phase = Phase::Over;
            events.push(Event::MatchEnd { winner: w });
        } else if self.cfg.intermission_frames == 0 {
            self.start_round();
        } else {
            self.phase = Phase::Intermission(self.cfg.intermission_frames);
        }
    }

    fn start_round(&mut self) {
        self.round += 1;
        self.round_frame = 0;
        self.fighters = Self::starting_fighters(&self.cfg, self.chars);
        self.projectiles = [None, None];
        self.phase = Phase::Playing;
    }

    /// Fingerprint of the whole state, for checking that two runs match.
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: i64| {
            for b in v.to_le_bytes() {
                h ^= b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        mix(self.frame as i64);
        mix(self.round as i64);
        mix(self.round_frame as i64);
        mix(self.wins[0] as i64);
        mix(self.wins[1] as i64);
        mix(match self.phase {
            Phase::Playing => -1,
            Phase::Intermission(n) => n as i64,
            Phase::Over => -2,
        });
        for f in &self.fighters {
            for v in [f.x, f.y, f.vx, f.vy, f.kb, f.facing, f.hp] {
                mix(v as i64);
            }
            let (kind, a, b) = match f.status {
                Status::Free => (0, 0, 0),
                Status::Attack { mv, t, has_hit } => (1, (mv as i64) * 2 + has_hit as i64, t as i64),
                Status::Hitstun(n) => (2, n as i64, 0),
                Status::Blockstun(n) => (3, n as i64, 0),
                Status::Knockdown(n) => (4, n as i64, 0),
            };
            mix(kind);
            mix(a);
            mix(b);
            mix(f.airborne as i64 | (f.crouching as i64) << 1 | (f.intent_pending as i64) << 2 | (f.air_attack_used as i64) << 3);
            mix(f.intent as i64);
            mix(f.land_lag as i64);
        }
        // Only shots in flight are mixed in, so a fight without any keeps
        // the hash it had before projectiles existed.
        for (owner, p) in self.projectiles.iter().enumerate() {
            if let Some(p) = p {
                mix(77 + owner as i64);
                mix(p.x as i64);
                mix(p.vx as i64);
                mix(p.ttl as i64);
            }
        }
        h
    }
}
