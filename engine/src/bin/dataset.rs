//! Writes training examples from scripted-bot fights, one JSON object per
//! line: {"obs": "<what the fighter read>", "action": "<what it chose>"}.
//!
//!   dataset [--matches N] [--seed N] [--out data.jsonl]
//!           [--c1 CHARACTER] [--c2 CHARACTER]
//!
//! Both sides are the rule bot answering in one token, so the examples show
//! a fast, reactive style: block what is coming, punish recoveries, close
//! distance, mix attacks.

use std::env;
use std::fs::File;
use std::io::{BufWriter, Write};

use weight_class_engine::bots::RuleBot;
use weight_class_engine::json::quote;
use weight_class_engine::{character_by_name, ClockConfig, Controller, FightConfig, MatchSession, BRAWLER};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut matches: u64 = 20;
    let mut seed: u64 = 1000;
    let mut out_path = "data.jsonl".to_string();
    let mut chars = [&BRAWLER, &BRAWLER];
    let character = |name: &str| character_by_name(name).unwrap_or_else(|| panic!("unknown character: {}", name));
    let mut i = 0;
    while i + 1 < args.len() {
        match args[i].as_str() {
            "--matches" => matches = args[i + 1].parse().expect("--matches needs a number"),
            "--seed" => seed = args[i + 1].parse().expect("--seed needs a number"),
            "--out" => out_path = args[i + 1].clone(),
            "--c1" => chars[0] = character(&args[i + 1]),
            "--c2" => chars[1] = character(&args[i + 1]),
            other => panic!("unknown option: {}", other),
        }
        i += 2;
    }

    let mut out = BufWriter::new(File::create(&out_path).expect("create output file"));
    let mut examples = 0u64;
    for m in 0..matches {
        let s = seed + m;
        let mut bots = [
            RuleBot::for_matchup(s * 2 + 1, 1, chars[0], chars[1]),
            RuleBot::for_matchup(s * 2 + 2, 1, chars[1], chars[0]),
        ];
        let mut session = MatchSession::new(FightConfig::default(), ClockConfig::default(), chars);
        while !session.is_over() {
            for (i, bot) in bots.iter_mut().enumerate() {
                if session.wants_decision(i) {
                    let obs = session.observe(i);
                    let decision = bot.decide(&obs);
                    writeln!(
                        out,
                        "{{\"obs\":{},\"action\":{}}}",
                        quote(&obs.to_text()),
                        quote(decision.action.name())
                    )
                    .unwrap();
                    examples += 1;
                    session.submit(i, decision);
                }
            }
            session.advance();
        }
    }
    out.flush().unwrap();
    println!("wrote {} examples from {} matches to {}", examples, matches, out_path);
}
