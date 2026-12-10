//! Move and character data. Distances are in stage units (the stage is
//! 10,000 wide), times are in frames at 60 frames per second.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MoveId {
    Light = 0,
    Heavy = 1,
    LowKick = 2,
    Overhead = 3,
    Throw = 4,
    Special = 5,
    /// Any attack pressed in the air.
    AirKick = 6,
}

impl MoveId {
    pub const ALL: [MoveId; 7] = [
        MoveId::Light,
        MoveId::Heavy,
        MoveId::LowKick,
        MoveId::Overhead,
        MoveId::Throw,
        MoveId::Special,
        MoveId::AirKick,
    ];

    pub fn name(self) -> &'static str {
        match self {
            MoveId::Light => "light",
            MoveId::Heavy => "heavy",
            MoveId::LowKick => "low_kick",
            MoveId::Overhead => "overhead",
            MoveId::Throw => "throw",
            MoveId::Special => "special",
            MoveId::AirKick => "air_kick",
        }
    }
}

/// What it takes to block a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guard {
    /// Blocked by either block.
    Mid,
    /// Must be blocked with `block_low`.
    Low,
    /// Must be blocked with `block_high`.
    High,
    /// Cannot be blocked.
    Throw,
}

impl Guard {
    pub fn describe(self) -> &'static str {
        match self {
            Guard::Mid => "blocked by either block",
            Guard::Low => "blocked by block_low only",
            Guard::High => "blocked by block_high only",
            Guard::Throw => "unblockable",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MoveDef {
    pub id: MoveId,
    /// Frames before the move can hit.
    pub startup: u16,
    /// Frames during which it can hit.
    pub active: u16,
    /// Frames after, during which the attacker cannot act.
    pub recovery: u16,
    pub damage: i32,
    /// Damage dealt through a block.
    pub chip: i32,
    /// How far past the attacker's front edge the move reaches. It connects
    /// when the gap between the two fighters is at most this.
    pub range: i32,
    /// Vertical band of the hitbox, relative to the attacker's feet.
    pub y_lo: i32,
    pub y_hi: i32,
    pub guard: Guard,
    pub hitstun: u16,
    pub blockstun: u16,
    /// Initial push speed applied to the defender on hit or block.
    pub pushback: i32,
    pub knockdown: bool,
    /// Forward movement per frame while lunging (from `advance_from` until
    /// the end of the active frames).
    pub advance: i32,
    pub advance_from: u16,
}

impl MoveDef {
    pub fn total(&self) -> u16 {
        self.startup + self.active + self.recovery
    }

    /// The largest gap the move can connect from, counting its lunge.
    pub fn reach(&self) -> i32 {
        let lunge_frames = (self.startup + self.active).saturating_sub(self.advance_from) as i32;
        self.range + self.advance * lunge_frames
    }
}

/// A shot fired by a ranged character's `special`. It flies level at a
/// fixed height, so it can be jumped over but not ducked.
#[derive(Clone, Copy, Debug)]
pub struct ProjectileDef {
    /// Stage units per frame.
    pub speed: i32,
    /// Frames it lives if it hits nothing.
    pub lifetime: u16,
    pub damage: i32,
    pub chip: i32,
    pub half_width: i32,
    /// Vertical band it occupies, measured from the floor.
    pub y_lo: i32,
    pub y_hi: i32,
    pub hitstun: u16,
    pub blockstun: u16,
    pub pushback: i32,
}

#[derive(Clone, Debug)]
pub struct CharacterDef {
    pub name: &'static str,
    pub max_hp: i32,
    pub walk_fwd: i32,
    pub walk_back: i32,
    pub jump_vy: i32,
    pub jump_vx: i32,
    pub gravity: i32,
    pub half_width: i32,
    pub stand_h: i32,
    pub crouch_h: i32,
    /// Indexed by `MoveId as usize`.
    pub moves: [MoveDef; 7],
    /// When set, `special` fires this instead of striking. Its frames come
    /// from the `special` move; the fighter can have one shot out at a time.
    pub projectile: Option<ProjectileDef>,
}

impl CharacterDef {
    pub fn mv(&self, id: MoveId) -> &MoveDef {
        &self.moves[id as usize]
    }
}

const fn strike(
    id: MoveId,
    frames: (u16, u16, u16),
    damage: i32,
    chip: i32,
    range: i32,
    band: (i32, i32),
    guard: Guard,
    stun: (u16, u16),
    pushback: i32,
) -> MoveDef {
    MoveDef {
        id,
        startup: frames.0,
        active: frames.1,
        recovery: frames.2,
        damage,
        chip,
        range,
        y_lo: band.0,
        y_hi: band.1,
        guard,
        hitstun: stun.0,
        blockstun: stun.1,
        pushback,
        knockdown: false,
        advance: 0,
        advance_from: 0,
    }
}

/// The first character: an all-rounder with no projectile.
pub static BRAWLER: CharacterDef = CharacterDef {
    name: "brawler",
    max_hp: 100,
    walk_fwd: 45,
    walk_back: 35,
    jump_vy: 220,
    jump_vx: 60,
    gravity: 12,
    half_width: 300,
    stand_h: 1700,
    crouch_h: 1100,
    moves: [
        // Fast poke. Too quick to react to, slightly unsafe on block.
        strike(MoveId::Light, (5, 3, 8), 5, 0, 600, (700, 1300), Guard::Mid, (14, 9), 40),
        // Big damage and reach, but slow enough to see coming and very
        // punishable if blocked or whiffed.
        strike(MoveId::Heavy, (13, 4, 20), 14, 1, 850, (700, 1500), Guard::Mid, (22, 14), 70),
        // Hits low: beats block_high. Jumping avoids it.
        strike(MoveId::LowKick, (7, 3, 12), 7, 0, 700, (0, 500), Guard::Low, (16, 10), 50),
        // Slow, beats block_low.
        strike(MoveId::Overhead, (20, 3, 16), 10, 0, 650, (800, 1700), Guard::High, (20, 10), 50),
        // Beats both blocks at point-blank range. Whiffs on airborne or
        // stunned opponents and has a long recovery.
        MoveDef {
            knockdown: true,
            ..strike(MoveId::Throw, (5, 2, 22), 12, 0, 250, (0, 1700), Guard::Throw, (0, 0), 60)
        },
        // Lunge: covers distance, knocks down, very unsafe on block.
        MoveDef {
            knockdown: true,
            advance: 90,
            advance_from: 10,
            ..strike(MoveId::Special, (18, 6, 26), 18, 3, 500, (500, 1500), Guard::Mid, (0, 16), 120)
        },
        // Jump-in. Must be blocked standing.
        strike(MoveId::AirKick, (5, 12, 0), 9, 0, 550, (-400, 700), Guard::High, (18, 12), 50),
    ],
    projectile: None,
};

/// Fast and fragile: quick, short, light hits and the best movement, but
/// the least health.
pub static DUELIST: CharacterDef = CharacterDef {
    name: "duelist",
    max_hp: 90,
    walk_fwd: 56,
    walk_back: 44,
    jump_vy: 220,
    jump_vx: 75,
    gravity: 12,
    half_width: 260,
    stand_h: 1650,
    crouch_h: 1050,
    moves: [
        strike(MoveId::Light, (4, 3, 6), 4, 0, 550, (700, 1300), Guard::Mid, (13, 8), 35),
        strike(MoveId::Heavy, (10, 4, 16), 11, 1, 805, (700, 1500), Guard::Mid, (20, 13), 60),
        strike(MoveId::LowKick, (6, 3, 10), 7, 0, 650, (0, 500), Guard::Low, (15, 9), 45),
        strike(MoveId::Overhead, (17, 3, 14), 7, 0, 600, (800, 1700), Guard::High, (18, 9), 45),
        MoveDef {
            knockdown: true,
            ..strike(MoveId::Throw, (5, 2, 22), 7, 0, 250, (0, 1700), Guard::Throw, (0, 0), 60)
        },
        // Dash strike: fast, long, and less unsafe than the brawler's lunge.
        MoveDef {
            knockdown: true,
            advance: 110,
            advance_from: 6,
            ..strike(MoveId::Special, (12, 5, 20), 19, 2, 450, (500, 1500), Guard::Mid, (0, 14), 100)
        },
        strike(MoveId::AirKick, (5, 12, 0), 7, 0, 520, (-400, 700), Guard::High, (17, 11), 45),
    ],
    projectile: None,
};

/// Slow and heavy: the most health and damage, long-reaching grabs, and
/// the worst movement.
pub static GRAPPLER: CharacterDef = CharacterDef {
    name: "grappler",
    max_hp: 120,
    walk_fwd: 30,
    walk_back: 24,
    jump_vy: 204,
    jump_vx: 45,
    gravity: 12,
    half_width: 360,
    stand_h: 1850,
    crouch_h: 1200,
    moves: [
        strike(MoveId::Light, (7, 3, 10), 6, 0, 650, (700, 1400), Guard::Mid, (15, 10), 45),
        strike(MoveId::Heavy, (16, 5, 24), 18, 2, 925, (700, 1600), Guard::Mid, (24, 15), 80),
        strike(MoveId::LowKick, (9, 3, 14), 5, 0, 750, (0, 500), Guard::Low, (17, 11), 55),
        strike(MoveId::Overhead, (22, 4, 18), 6, 0, 700, (800, 1850), Guard::High, (21, 11), 55),
        // A grab with real reach.
        MoveDef {
            knockdown: true,
            ..strike(MoveId::Throw, (6, 2, 24), 14, 0, 420, (0, 1850), Guard::Throw, (0, 0), 70)
        },
        // Charging grab: unblockable, so the answer is to jump or to hit
        // first. Whiffs on airborne or stunned opponents like any throw.
        MoveDef {
            knockdown: true,
            advance: 70,
            advance_from: 8,
            ..strike(MoveId::Special, (20, 6, 30), 28, 0, 350, (0, 1850), Guard::Throw, (0, 0), 90)
        },
        strike(MoveId::AirKick, (6, 12, 0), 14, 0, 600, (-400, 700), Guard::High, (19, 13), 55),
    ],
    projectile: None,
};

/// Ranged: `special` fires a shot across the stage. Weaker up close.
pub static SLINGER: CharacterDef = CharacterDef {
    name: "slinger",
    max_hp: 92,
    walk_fwd: 40,
    walk_back: 32,
    jump_vy: 220,
    jump_vx: 60,
    gravity: 12,
    half_width: 280,
    stand_h: 1700,
    crouch_h: 1100,
    moves: [
        strike(MoveId::Light, (6, 3, 9), 6, 0, 600, (700, 1300), Guard::Mid, (14, 9), 45),
        strike(MoveId::Heavy, (14, 4, 22), 12, 1, 925, (700, 1500), Guard::Mid, (22, 14), 90),
        strike(MoveId::LowKick, (8, 3, 13), 6, 0, 750, (0, 500), Guard::Low, (16, 10), 60),
        strike(MoveId::Overhead, (21, 3, 17), 12, 0, 600, (800, 1700), Guard::High, (20, 10), 50),
        MoveDef {
            knockdown: true,
            ..strike(MoveId::Throw, (6, 2, 24), 14, 0, 230, (0, 1700), Guard::Throw, (0, 0), 90)
        },
        // Fires the shot below on its first active frame. The damage and
        // stun numbers here mirror the projectile, for move tables.
        strike(MoveId::Special, (15, 2, 24), 11, 1, 0, (700, 1300), Guard::Mid, (16, 10), 60),
        strike(MoveId::AirKick, (5, 12, 0), 9, 0, 550, (-400, 700), Guard::High, (18, 12), 50),
    ],
    projectile: Some(ProjectileDef {
        speed: 105,
        lifetime: 80,
        damage: 11,
        chip: 1,
        half_width: 120,
        y_lo: 700,
        y_hi: 1300,
        hitstun: 16,
        blockstun: 10,
        pushback: 70,
    }),
};

pub static ALL_CHARACTERS: [&CharacterDef; 4] = [&BRAWLER, &DUELIST, &GRAPPLER, &SLINGER];

pub fn character_by_name(name: &str) -> Option<&'static CharacterDef> {
    ALL_CHARACTERS.iter().copied().find(|c| c.name == name)
}
