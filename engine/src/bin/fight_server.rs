//! Runs one match and asks an outside process for each decision.
//!
//! The server owns the whole fight. It talks to its parent over stdin and
//! stdout, one JSON object per line:
//!
//!   out  {"type":"hello","protocol":2,"characters":["brawler","slinger"],
//!         "actions":[...],"rules":["...","..."]}
//!   out  {"type":"observe","fighter":0,"frame":12,"text":"..."}
//!   in   {"action":"light","tokens":1,"thinking":null}
//!   out  {"type":"event","frame":40,"text":"..."}
//!   out  {"type":"result","winner":0,"wins":[2,0],"total_frames":1405,...}
//!
//! Every "observe" must be answered with exactly one line before the fight
//! continues. A side can also be played by a built-in bot, in which case no
//! "observe" lines are sent for it. `rules` holds one text per fighter: its
//! own move table, plus the opponent's when the characters differ.
//!
//!   fight_server [--p1 external|rule[:TOKENS]|random] [--p2 ...]
//!                [--c1 CHARACTER] [--c2 CHARACTER]
//!                [--seed N] [--out replay.json]
//!                [--base-latency N] [--frames-per-token N]
//!                [--round-seconds N] [--rounds-to-win N]

use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::process::exit;

use weight_class_engine::bots::{RandomBot, RuleBot};
use weight_class_engine::json::{parse_flat_object, quote, Value};
use weight_class_engine::sim::FPS;
use weight_class_engine::{
    character_by_name, rules_text_vs, Action, CharacterDef, ClockConfig, Controller, Decision, Event, FightConfig,
    MatchSession, BRAWLER,
};

enum Side {
    External,
    Bot(Box<dyn Controller>),
}

fn fail(message: &str) -> ! {
    println!("{{\"type\":\"error\",\"message\":{}}}", quote(message));
    let _ = io::stdout().flush();
    exit(1);
}

fn parse_side(spec: &str, seed: u64, me: &'static CharacterDef, opp: &'static CharacterDef) -> Side {
    let mut parts = spec.split(':');
    match parts.next() {
        Some("external") => Side::External,
        Some("random") => Side::Bot(Box::new(RandomBot::new(seed))),
        Some("rule") => {
            let tokens = parts.next().map_or(1, |t| t.parse().unwrap_or_else(|_| fail("bad rule bot token count")));
            Side::Bot(Box::new(RuleBot::for_matchup(seed, tokens, me, opp)))
        }
        _ => fail(&format!("unknown player kind: {}", spec)),
    }
}

fn read_decision(line: &str) -> Result<Decision, String> {
    let fields = parse_flat_object(line)?;
    let mut action = None;
    let mut tokens = 1u32;
    let mut thinking = None;
    for (key, value) in fields {
        match (key.as_str(), value) {
            ("action", Value::Str(name)) => {
                action = Some(Action::from_name(&name).ok_or(format!("unknown action: {}", name))?);
            }
            ("tokens", Value::Num(n)) if n >= 0.0 && n <= 1_000_000.0 => tokens = n as u32,
            ("tokens", _) => return Err("tokens must be a number from 0 to 1000000".to_string()),
            ("thinking", Value::Str(text)) if !text.is_empty() => thinking = Some(text),
            _ => {}
        }
    }
    Ok(Decision { action: action.ok_or("missing action")?, tokens, thinking })
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut specs = ["external".to_string(), "rule".to_string()];
    let mut seed: u64 = 1;
    let mut out_path: Option<String> = None;
    let mut clock = ClockConfig::default();
    let mut cfg = FightConfig::default();
    let mut chars: [&'static CharacterDef; 2] = [&BRAWLER, &BRAWLER];

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let value = args.get(i + 1).unwrap_or_else(|| fail(&format!("{} needs a value", flag)));
        let number = || value.parse::<u32>().unwrap_or_else(|_| fail(&format!("{} needs a number", flag)));
        match flag {
            "--p1" => specs[0] = value.clone(),
            "--p2" => specs[1] = value.clone(),
            "--c1" | "--c2" => {
                let side = if flag == "--c1" { 0 } else { 1 };
                chars[side] = character_by_name(value).unwrap_or_else(|| fail(&format!("unknown character: {}", value)));
            }
            "--seed" => seed = value.parse().unwrap_or_else(|_| fail("--seed needs a number")),
            "--out" => out_path = Some(value.clone()),
            "--base-latency" => clock.base_latency = number(),
            "--frames-per-token" => clock.frames_per_token = number(),
            "--round-seconds" => cfg.round_frames = number() * FPS,
            "--rounds-to-win" => {
                cfg.rounds_to_win = number().clamp(1, 10) as u8;
                cfg.max_rounds = cfg.rounds_to_win * 2 + 1;
            }
            _ => fail(&format!("unknown option: {}", flag)),
        }
        i += 2;
    }

    let mut sides = [
        parse_side(&specs[0], seed * 2 + 1, chars[0], chars[1]),
        parse_side(&specs[1], seed * 2 + 2, chars[1], chars[0]),
    ];
    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    let actions: Vec<String> = Action::ALL.iter().map(|a| quote(a.name())).collect();
    writeln!(
        out,
        "{{\"type\":\"hello\",\"protocol\":2,\"characters\":[{},{}],\"actions\":[{}],\"rules\":[{},{}]}}",
        quote(chars[0].name),
        quote(chars[1].name),
        actions.join(","),
        quote(&rules_text_vs(chars[0], chars[1], clock.base_latency, clock.frames_per_token)),
        quote(&rules_text_vs(chars[1], chars[0], clock.base_latency, clock.frames_per_token))
    )
    .unwrap();
    out.flush().unwrap();

    let mut session = MatchSession::new(cfg, clock, chars);
    while !session.is_over() {
        for (i, side) in sides.iter_mut().enumerate() {
            if !session.wants_decision(i) {
                continue;
            }
            let obs = session.observe(i);
            let decision = match side {
                Side::Bot(bot) => bot.decide(&obs),
                Side::External => {
                    writeln!(
                        out,
                        "{{\"type\":\"observe\",\"fighter\":{},\"frame\":{},\"text\":{}}}",
                        i,
                        obs.frame,
                        quote(&obs.to_text())
                    )
                    .unwrap();
                    out.flush().unwrap();
                    let line = match lines.next() {
                        Some(Ok(line)) => line,
                        _ => fail("input closed while waiting for a decision"),
                    };
                    read_decision(&line).unwrap_or_else(|e| fail(&format!("bad decision: {}", e)))
                }
            };
            session.submit(i, decision);
        }
        for event in session.advance() {
            let hp = [session.fight.fighters[0].hp, session.fight.fighters[1].hp];
            let text = match event {
                Event::Hit { attacker, mv, blocked, damage } => format!(
                    "fighter {} {} with {} for {} (hp {} / {})",
                    attacker,
                    if blocked { "is blocked" } else { "hits" },
                    mv.name(),
                    damage,
                    hp[0],
                    hp[1]
                ),
                Event::RoundEnd { round, winner, timeout } => format!(
                    "round {} over{}: {}",
                    round,
                    if timeout { " on time" } else { "" },
                    winner.map_or("draw".to_string(), |w| format!("fighter {} wins", w))
                ),
                Event::MatchEnd { winner } => {
                    format!("match over: {}", winner.map_or("draw".to_string(), |w| format!("fighter {} wins", w)))
                }
            };
            writeln!(out, "{{\"type\":\"event\",\"frame\":{},\"text\":{}}}", session.fight.frame, quote(&text)).unwrap();
        }
    }

    let log = session.into_log();
    if let Some(path) = &out_path {
        if let Err(e) = fs::write(path, log.to_json()) {
            fail(&format!("could not write {}: {}", path, e));
        }
    }
    writeln!(
        out,
        "{{\"type\":\"result\",\"winner\":{},\"wins\":[{},{}],\"total_frames\":{},\"decisions\":{},\"final_hash\":\"{:016x}\",\"log\":{}}}",
        log.winner.map_or("null".to_string(), |w| w.to_string()),
        log.wins[0],
        log.wins[1],
        log.total_frames,
        log.decisions.len(),
        log.final_hash,
        out_path.as_deref().map_or("null".to_string(), quote)
    )
    .unwrap();
    out.flush().unwrap();
}
