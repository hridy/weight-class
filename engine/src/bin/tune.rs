//! Searches for character numbers that make the rule bot's matchups even.
//!
//!   cargo run --release --bin tune -- [steps] [matches-per-pairing] [seed]
//!
//! It starts from the numbers in `character.rs`, nudges one number at a
//! time (health, walk speed, a move's damage, the shot), and keeps a nudge
//! when the six cross-character win rates move closer to 50 percent. The
//! brawler is never touched. It prints the best numbers found; copying them
//! into `character.rs` is done by hand.
//!
//! Use at least 3000 matches per pairing. With fewer, the search fits the
//! luck of its own sample and the result does not hold on other seeds.
//!
//! The search plays on seeds from 100,000 up, so `demo matchups`, which
//! plays seeds from 0, is a fair check of the result.

use std::env;

use weight_class_engine::bots::RuleBot;
use weight_class_engine::rng::Rng;
use weight_class_engine::{run_match, CharacterDef, ClockConfig, FightConfig, MoveId, ALL_CHARACTERS};

const FIRST_SEED: u64 = 100_000;

type Roster = [&'static CharacterDef; 4];

fn win_rate(a: &'static CharacterDef, b: &'static CharacterDef, n: u64) -> f64 {
    let mut points = 0u64;
    for k in 0..n {
        let seed = FIRST_SEED + k;
        let a_side = (k % 2) as usize;
        let chars = if a_side == 0 { [a, b] } else { [b, a] };
        let mut p = RuleBot::for_matchup(seed * 2 + 1, 1, chars[0], chars[1]);
        let mut q = RuleBot::for_matchup(seed * 2 + 2, 1, chars[1], chars[0]);
        match run_match(FightConfig::default(), ClockConfig::default(), chars, [&mut p, &mut q]).winner {
            Some(w) if w == a_side => points += 2,
            Some(_) => {}
            None => points += 1,
        }
    }
    points as f64 * 50.0 / n as f64
}

/// Win rates for the six pairings. Only pairings that include `changed`
/// are replayed; the rest are copied from `known`.
fn rates(roster: &Roster, n: u64, changed: Option<usize>, known: &[f64]) -> Vec<f64> {
    let mut v = Vec::new();
    for i in 0..4 {
        for j in i + 1..4 {
            let stale = changed.map_or(true, |c| c == i || c == j);
            v.push(if stale { win_rate(roster[i], roster[j], n) } else { known[v.len()] });
        }
    }
    v
}

fn loss(rates: &[f64]) -> f64 {
    rates.iter().map(|r| (r - 50.0) * (r - 50.0)).sum()
}

/// Change one number of one character, staying inside limits that keep
/// each archetype recognisable. Returns false if the nudge was refused.
fn nudge(c: &mut CharacterDef, design: &CharacterDef, rng: &mut Rng) -> bool {
    let up = rng.below(2) == 0;
    let by = |n: i32| if up { n } else { -n };
    let (hp, walk) = match c.name {
        "duelist" => ((70, 90), (55, 75)),
        "grappler" => ((115, 150), (24, 36)),
        _ => ((80, 100), (36, 48)),
    };
    match rng.below(if c.projectile.is_some() { 14 } else { 11 }) {
        0 | 1 => c.max_hp = (c.max_hp + by(1 + rng.below(4) as i32)).clamp(hp.0, hp.1),
        2 => {
            c.walk_fwd = (c.walk_fwd + by(2)).clamp(walk.0, walk.1);
            c.walk_back = c.walk_fwd * 4 / 5;
        }
        3 => {
            let m = &mut c.moves[MoveId::Heavy as usize];
            m.range = (m.range + by(25)).clamp(700, 1000);
        }
        n @ 4..=10 => {
            // Damage stays within a quarter of where this run started.
            let m = &mut c.moves[(n - 4) as usize];
            let designed = design.moves[(n - 4) as usize].damage;
            let next = m.damage + by(1);
            if next < designed * 3 / 4 || next > designed * 5 / 4 + 1 {
                return false;
            }
            m.damage = next;
        }
        n => {
            let p = c.projectile.as_mut().unwrap();
            match n {
                11 => p.damage = (p.damage + by(1)).clamp(5, 11),
                12 => p.pushback = (p.pushback + by(10)).clamp(30, 160),
                _ => p.speed = (p.speed + by(5)).clamp(70, 130),
            }
            c.moves[MoveId::Special as usize].damage = p.damage;
        }
    }
    true
}

fn show(c: &CharacterDef) {
    let dmg: Vec<String> = MoveId::ALL.iter().map(|id| format!("{} {}", id.name(), c.mv(*id).damage)).collect();
    println!(
        "{}: hp {}, walk {}/{}, heavy range {}, damage: {}",
        c.name,
        c.max_hp,
        c.walk_fwd,
        c.walk_back,
        c.mv(MoveId::Heavy).range,
        dmg.join(", ")
    );
    if let Some(p) = c.projectile {
        println!("  shot: damage {}, pushback {}, speed {}", p.damage, p.pushback, p.speed);
    }
}

fn main() {
    let arg = |n: usize, default: u64| env::args().nth(n).and_then(|s| s.parse().ok()).unwrap_or(default);
    let (steps, n, seed) = (arg(1, 200), arg(2, 3000), arg(3, 1));
    let mut rng = Rng::new(seed);
    let mut roster: Roster = ALL_CHARACTERS;
    let mut current = rates(&roster, n, None, &[]);
    let mut best = loss(&current);
    println!("start: loss {:.0}", best);
    for step in 0..steps {
        let who = 1 + rng.below(3) as usize;
        let mut c = roster[who].clone();
        if !nudge(&mut c, ALL_CHARACTERS[who], &mut rng) {
            continue;
        }
        let mut trial = roster;
        // Leaked on purpose: characters are `&'static` everywhere else, and
        // this tool runs once and exits.
        trial[who] = Box::leak(Box::new(c));
        let trial_rates = rates(&trial, n, Some(who), &current);
        let l = loss(&trial_rates);
        if l < best {
            best = l;
            roster = trial;
            current = trial_rates;
            println!("step {}: loss {:.0}", step, best);
        }
    }
    println!("\nbest numbers found (worst pairing is {:.1} points from even):", {
        current.iter().map(|r| (r - 50.0).abs()).fold(0.0, f64::max)
    });
    for c in &roster[1..] {
        show(c);
    }
}
