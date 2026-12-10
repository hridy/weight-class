//! Runs scripted bots against each other.
//!
//!   cargo run --release --bin demo                 one narrated fight
//!   cargo run --release --bin demo -- series 200   fast bot vs slow bot
//!   cargo run --release --bin demo -- replay out.json [seed]
//!   cargo run --release --bin demo -- rules        prompt text for a model

use std::env;
use std::fs;

use weight_class_engine::bots::RuleBot;
use weight_class_engine::replay::replay;
use weight_class_engine::{
    rules_text, run_match, ClockConfig, Event, FightConfig, MatchLog, MatchSession, BRAWLER,
};
use weight_class_engine::runner::Controller;

fn fight(seed: u64, tokens: [u32; 2]) -> MatchLog {
    let mut a = RuleBot::new(seed * 2 + 1, tokens[0]);
    let mut b = RuleBot::new(seed * 2 + 2, tokens[1]);
    run_match(FightConfig::default(), ClockConfig::default(), [&BRAWLER, &BRAWLER], [&mut a, &mut b])
}

fn narrate(seed: u64) {
    let mut bots = [RuleBot::new(seed * 2 + 1, 1), RuleBot::new(seed * 2 + 2, 1)];
    let mut s = MatchSession::new(FightConfig::default(), ClockConfig::default(), [&BRAWLER, &BRAWLER]);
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

fn series(n: u64, slow_tokens: u32) {
    // The same bot on both sides. One answers in 1 token, the other spends
    // `slow_tokens` per decision. Sides alternate so position cannot matter.
    let (mut fast, mut slow, mut draws) = (0, 0, 0);
    let mut frames: u64 = 0;
    for seed in 0..n {
        let fast_side = (seed % 2) as usize;
        let mut tokens = [slow_tokens; 2];
        tokens[fast_side] = 1;
        let log = fight(seed, tokens);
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
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => narrate(1),
        Some("series") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(200);
            let slow = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(12);
            series(n, slow);
        }
        Some("replay") => {
            let path = args.get(1).expect("usage: demo replay <out.json> [seed]");
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            let log = fight(seed, [1, 1]);
            let again = replay(&log).expect("known characters");
            assert_eq!(again.state_hash(), log.final_hash, "replay diverged");
            fs::write(path, log.to_json()).expect("write replay");
            println!("wrote {} ({} inputs, replay check passed)", path, log.inputs.len());
        }
        Some("rules") => {
            let c = ClockConfig::default();
            print!("{}", rules_text(&BRAWLER, c.base_latency, c.frames_per_token));
        }
        Some(other) => eprintln!("unknown command: {}", other),
    }
}
