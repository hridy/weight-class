//! Runs scripted bots against each other.
//!
//!   cargo run --release --bin demo                 one narrated fight
//!   cargo run --release --bin demo -- series 200   fast bot vs slow bot
//!   cargo run --release --bin demo -- replay out.json [seed]
//!   cargo run --release --bin demo -- rules [character] [opponent]
//!                                                  prompt text for a model
//!   cargo run --release --bin demo -- matchups 400 win rates for every pairing
//!
//! Add `--c1 NAME --c2 NAME` to pick characters (brawler, duelist, grappler,
//! slinger) for the fight, series and replay commands.

use std::env;
use std::fs;

use weight_class_engine::bots::RuleBot;
use weight_class_engine::replay::replay;
use weight_class_engine::{
    character_by_name, rules_text_vs, run_match, CharacterDef, ClockConfig, Event, FightConfig, MatchLog,
    MatchSession, ALL_CHARACTERS, BRAWLER,
};

type Chars = [&'static CharacterDef; 2];

fn bots(seed: u64, tokens: [u32; 2], chars: Chars) -> [RuleBot; 2] {
    [
        RuleBot::for_matchup(seed * 2 + 1, tokens[0], chars[0], chars[1]),
        RuleBot::for_matchup(seed * 2 + 2, tokens[1], chars[1], chars[0]),
    ]
}
use weight_class_engine::runner::Controller;

fn fight(seed: u64, tokens: [u32; 2], chars: Chars) -> MatchLog {
    let [mut a, mut b] = bots(seed, tokens, chars);
    run_match(FightConfig::default(), ClockConfig::default(), chars, [&mut a, &mut b])
}

fn narrate(seed: u64, chars: Chars) {
    let mut bots = bots(seed, [1, 1], chars);
    println!("fighter 0 is the {}, fighter 1 is the {}", chars[0].name, chars[1].name);
    let mut s = MatchSession::new(FightConfig::default(), ClockConfig::default(), chars);
    let mut shown_obs = false;
    while !s.is_over() {
        for i in 0..2 {
            if s.wants_decision(i) {
                let obs = s.observe(i);
                if !shown_obs && s.fight.frame > 120 && i == 0 {
                    println!("--- what fighter 0 reads at frame {} ---\n{}\n---", s.fight.frame, obs.to_text());
                    shown_obs = true;
                }
                let d = bots[i].decide(&obs);
                s.submit(i, d);
            }
        }
        for e in s.advance() {
            let f = s.fight.frame;
            let hp = [s.fight.fighters[0].hp, s.fight.fighters[1].hp];
            match e {
                Event::Hit { attacker, mv, blocked, damage } => println!(
                    "f{:>5}  fighter {} {} with {:<9} for {:>2}   hp {:>3} / {:>3}",
                    f,
                    attacker,
                    if blocked { "is blocked" } else { "hits      " },
                    mv.name(),
                    damage,
                    hp[0],
                    hp[1]
                ),
                Event::RoundEnd { round, winner, timeout } => println!(
                    "f{:>5}  round {} over{}: {}",
                    f,
                    round,
                    if timeout { " (time)" } else { "" },
                    winner.map_or("draw".to_string(), |w| format!("fighter {} wins", w))
                ),
                Event::MatchEnd { winner } => println!(
                    "f{:>5}  match over: {}",
                    f,
                    winner.map_or("draw".to_string(), |w| format!("fighter {} wins", w))
                ),
            }
        }
    }
    let log = s.into_log();
    println!(
        "{} frames ({:.1}s of game time), {} decisions",
        log.total_frames,
        log.total_frames as f64 / 60.0,
        log.decisions.len()
    );
}

/// Share of matches character `a` wins against character `b`, in percent,
/// with a draw counted as half a win. Sides alternate every match.
fn win_rate(a: &'static CharacterDef, b: &'static CharacterDef, n: u64) -> f64 {
    let mut points = 0u64;
    for seed in 0..n {
        let a_side = (seed % 2) as usize;
        let chars = if a_side == 0 { [a, b] } else { [b, a] };
        match fight(seed, [1, 1], chars).winner {
            Some(w) if w == a_side => points += 2,
            Some(_) => {}
            None => points += 1,
        }
    }
    points as f64 * 50.0 / n as f64
}

fn matchups(n: u64) {
    println!("Win rate of the row character against the column character, in percent,");
    println!("over {} rule-bot matches per pairing with sides alternated. A draw counts as half.", n);
    print!("\n| |");
    for c in ALL_CHARACTERS {
        print!(" {} |", c.name);
    }
    print!("\n| --- |");
    for _ in ALL_CHARACTERS {
        print!(" --- |");
    }
    println!();
    // Each pairing is played once and shown from both sides, so the two
    // halves of the table always agree.
    let mut table = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in i..4 {
            table[i][j] = win_rate(ALL_CHARACTERS[i], ALL_CHARACTERS[j], n);
            table[j][i] = if i == j { table[i][j] } else { 100.0 - table[i][j] };
        }
    }
    for (a, row) in ALL_CHARACTERS.iter().zip(table) {
        print!("| **{}** |", a.name);
        for rate in row {
            print!(" {:.1} |", rate);
        }
        println!();
    }
}

fn series(n: u64, slow_tokens: u32, chars: Chars) {
    // The same bot on both sides. One answers in 1 token, the other spends
    // `slow_tokens` per decision. Sides alternate so position cannot matter.
    let (mut fast, mut slow, mut draws) = (0, 0, 0);
    let mut frames: u64 = 0;
    for seed in 0..n {
        let fast_side = (seed % 2) as usize;
        let mut tokens = [slow_tokens; 2];
        tokens[fast_side] = 1;
        let log = fight(seed, tokens, chars);
        frames += log.total_frames as u64;
        match log.winner {
            Some(w) if w == fast_side => fast += 1,
            Some(_) => slow += 1,
            None => draws += 1,
        }
    }
    println!("{} matches, 1 token per decision vs {} tokens per decision", n, slow_tokens);
    println!("fast wins {}, slow wins {}, draws {}", fast, slow, draws);
    println!("average match length {:.1}s of game time", frames as f64 / n as f64 / 60.0);
}

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let mut chars: Chars = [&BRAWLER, &BRAWLER];
    for (flag, side) in [("--c1", 0), ("--c2", 1)] {
        if let Some(at) = args.iter().position(|a| a == flag) {
            let name = args.get(at + 1).unwrap_or_else(|| panic!("{} needs a character name", flag)).clone();
            chars[side] = character_by_name(&name).unwrap_or_else(|| panic!("unknown character: {}", name));
            args.drain(at..at + 2);
        }
    }
    match args.first().map(String::as_str) {
        None => narrate(1, chars),
        Some("matchups") => matchups(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(400)),
        Some("series") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(200);
            let slow = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(12);
            series(n, slow, chars);
        }
        Some("replay") => {
            let path = args.get(1).expect("usage: demo replay <out.json> [seed]");
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            let log = fight(seed, [1, 1], chars);
            let again = replay(&log).expect("known characters");
            assert_eq!(again.state_hash(), log.final_hash, "replay diverged");
            fs::write(path, log.to_json()).expect("write replay");
            println!("wrote {} ({} inputs, replay check passed)", path, log.inputs.len());
        }
        Some("rules") => {
            let c = ClockConfig::default();
            let pick = |n: usize, default: &'static CharacterDef| match args.get(n) {
                Some(name) => character_by_name(name).unwrap_or_else(|| panic!("unknown character: {}", name)),
                None => default,
            };
            let me = pick(1, chars[0]);
            let opp = pick(2, if args.len() > 1 { me } else { chars[1] });
            print!("{}", rules_text_vs(me, opp, c.base_latency, c.frames_per_token));
        }
        Some(other) => eprintln!("unknown command: {}", other),
    }
}
