use weight_class_engine::bots::RuleBot;
use weight_class_engine::replay::replay;
use weight_class_engine::{
    character_by_name, rules_text, rules_text_vs, run_match, Action, CharacterDef, ClockConfig, Event, Fight,
    FightConfig, MatchSession, MoveId, Status, ALL_CHARACTERS, BRAWLER, DUELIST, GRAPPLER, SLINGER,
};

type Chars = [&'static CharacterDef; 2];

/// Two fighters standing `gap` apart, facing each other, mid-stage.
fn at_gap(chars: Chars, gap: i32) -> Fight {
    let mut f = Fight::new(FightConfig::default(), chars);
    f.fighters[0].x = 3000;
    f.fighters[1].x = 3000 + chars[0].half_width + chars[1].half_width + gap;
    f
}

/// Fighter 0 does `attack` once while fighter 1 holds `defence`.
fn exchange(chars: Chars, gap: i32, attack: Action, defence: Action, frames: u32) -> (Vec<Event>, Fight) {
    let mut f = at_gap(chars, gap);
    let mut events = f.step([Some(attack), Some(defence)]);
    for _ in 0..frames {
        events.extend(f.step([None, None]));
    }
    (events, f)
}

fn first_hit(events: &[Event]) -> Option<(MoveId, bool, i32)> {
    events.iter().find_map(|e| match e {
        Event::Hit { attacker: 0, mv, blocked, damage } => Some((*mv, *blocked, *damage)),
        _ => None,
    })
}

fn bot_match(chars: Chars, seed: u64) -> weight_class_engine::MatchLog {
    let mut a = RuleBot::for_matchup(seed * 2 + 1, 1, chars[0], chars[1]);
    let mut b = RuleBot::for_matchup(seed * 2 + 2, 1, chars[1], chars[0]);
    run_match(FightConfig::default(), ClockConfig::default(), chars, [&mut a, &mut b])
}

// ---- the roster ----

#[test]
fn there_are_four_characters_and_each_is_found_by_name() {
    let names: Vec<&str> = ALL_CHARACTERS.iter().map(|c| c.name).collect();
    assert_eq!(names, ["brawler", "duelist", "grappler", "slinger"]);
    for c in ALL_CHARACTERS {
        assert_eq!(character_by_name(c.name).unwrap().name, c.name);
    }
    assert!(character_by_name("wizard").is_none());
}

#[test]
fn every_move_table_is_in_move_order_and_can_finish() {
    for c in ALL_CHARACTERS {
        for id in MoveId::ALL {
            let m = c.mv(id);
            assert_eq!(m.id, id, "{} {:?}", c.name, id);
            assert!(m.startup > 0 && m.active > 0 && m.damage > 0, "{} {:?}", c.name, id);
        }
        assert!(c.crouch_h < c.stand_h);
    }
}

#[test]
fn the_brawler_and_its_bot_fight_exactly_as_before() {
    // Recorded on main before the other characters existed. A trained
    // adapter depends on the brawler's numbers and on these snapshots.
    let mut a = RuleBot::new(3, 1);
    let mut b = RuleBot::new(4, 3);
    let log = run_match(FightConfig::default(), ClockConfig::default(), [&BRAWLER, &BRAWLER], [&mut a, &mut b]);
    assert_eq!(log.final_hash, 0x6156_aa8f_8ace_b119);
    assert_eq!(log.total_frames, 2918);

    let rules = rules_text(&BRAWLER, 6, 2);
    assert!(rules.contains("- special: damage 18, range 500, startup 18f, recovery 32f, blocked by either block, knocks down\n"));
    assert_eq!(rules_text_vs(&BRAWLER, &BRAWLER, 6, 2), rules);
}

// ---- duelist: fast and fragile ----

#[test]
fn the_duelist_is_the_fastest_and_the_most_fragile() {
    for other in [&BRAWLER, &GRAPPLER, &SLINGER] {
        assert!(DUELIST.max_hp < other.max_hp, "{}", other.name);
        assert!(DUELIST.walk_fwd > other.walk_fwd, "{}", other.name);
        assert!(DUELIST.mv(MoveId::Light).startup < other.mv(MoveId::Light).startup, "{}", other.name);
    }
}

#[test]
fn the_duelist_outruns_the_brawler() {
    let mut f = at_gap([&DUELIST, &BRAWLER], 2000);
    let start = [f.fighters[0].x, f.fighters[1].x];
    f.step([Some(Action::WalkForward), Some(Action::WalkForward)]);
    for _ in 0..9 {
        f.step([None, None]);
    }
    let moved = [f.fighters[0].x - start[0], start[1] - f.fighters[1].x];
    assert_eq!(moved, [10 * DUELIST.walk_fwd, 10 * BRAWLER.walk_fwd]);
    assert!(moved[0] > moved[1]);
}

#[test]
fn the_duelists_light_beats_the_brawlers_light_when_pressed_together() {
    let mut f = at_gap([&DUELIST, &BRAWLER], 300);
    let mut events = f.step([Some(Action::Light), Some(Action::Light)]);
    for _ in 0..30 {
        events.extend(f.step([None, None]));
    }
    let hitters: Vec<usize> = events
        .iter()
        .filter_map(|e| match e {
            Event::Hit { attacker, .. } => Some(*attacker),
            _ => None,
        })
        .collect();
    assert_eq!(hitters, [0]);
}

#[test]
fn the_duelists_dash_covers_ground_and_knocks_down() {
    let reach = DUELIST.mv(MoveId::Special).reach();
    assert!(reach > DUELIST.mv(MoveId::Special).range + 500);
    let (events, f) = exchange([&DUELIST, &BRAWLER], reach - 100, Action::Special, Action::Idle, 60);
    let dmg = DUELIST.mv(MoveId::Special).damage;
    assert_eq!(first_hit(&events), Some((MoveId::Special, false, dmg)));
    assert_eq!(f.fighters[1].hp, BRAWLER.max_hp - dmg);
    let (events, _) = exchange([&DUELIST, &BRAWLER], reach + 300, Action::Special, Action::Idle, 60);
    assert_eq!(first_hit(&events), None);
}

// ---- grappler: slow and heavy ----

#[test]
fn the_grappler_is_the_slowest_and_the_toughest() {
    for other in [&BRAWLER, &DUELIST, &SLINGER] {
        assert!(GRAPPLER.max_hp > other.max_hp, "{}", other.name);
        assert!(GRAPPLER.walk_fwd < other.walk_fwd, "{}", other.name);
        assert!(GRAPPLER.mv(MoveId::Heavy).damage > other.mv(MoveId::Heavy).damage, "{}", other.name);
    }
}

#[test]
fn the_grapplers_throw_reaches_where_the_brawlers_cannot() {
    let gap = BRAWLER.mv(MoveId::Throw).range + 100;
    assert!(gap <= GRAPPLER.mv(MoveId::Throw).range);
    let (events, _) = exchange([&GRAPPLER, &BRAWLER], gap, Action::Throw, Action::BlockHigh, 60);
    assert_eq!(first_hit(&events), Some((MoveId::Throw, false, GRAPPLER.mv(MoveId::Throw).damage)));
    let (events, _) = exchange([&BRAWLER, &GRAPPLER], gap, Action::Throw, Action::BlockHigh, 60);
    assert_eq!(first_hit(&events), None);
}

#[test]
fn the_charging_grab_beats_both_blocks_from_a_distance() {
    let m = GRAPPLER.mv(MoveId::Special);
    for block in [Action::BlockHigh, Action::BlockLow] {
        let (events, f) = exchange([&GRAPPLER, &BRAWLER], 1200, Action::Special, block, 80);
        assert_eq!(first_hit(&events), Some((MoveId::Special, false, m.damage)), "{:?}", block);
        assert!(matches!(f.fighters[1].status, Status::Knockdown(_) | Status::Free));
        assert_eq!(f.fighters[1].hp, BRAWLER.max_hp - m.damage);
    }
}

#[test]
fn the_charging_grab_misses_a_jumping_opponent() {
    let (events, f) = exchange([&GRAPPLER, &BRAWLER], 600, Action::Special, Action::Idle, 0);
    assert!(events.is_empty());
    // The defender jumps once the grab is on its way.
    let mut f = f;
    let mut events = Vec::new();
    for t in 0..80 {
        let jump = if t == 8 { Some(Action::Jump) } else { None };
        events.extend(f.step([None, jump]));
    }
    assert_eq!(first_hit(&events), None);
    assert_eq!(f.fighters[1].hp, BRAWLER.max_hp);
}

// ---- slinger: ranged ----

/// Fighter 0, a slinger, fires at a brawler `gap` away doing `defence`.
fn shot(gap: i32, defence: Action, frames: u32) -> (Vec<Event>, Fight) {
    exchange([&SLINGER, &BRAWLER], gap, Action::Special, defence, frames)
}

#[test]
fn the_slingers_special_fires_a_shot_that_hits_across_the_stage() {
    let p = SLINGER.projectile.unwrap();
    let (events, f) = shot(3000, Action::Idle, 80);
    assert_eq!(first_hit(&events), Some((MoveId::Special, false, p.damage)));
    assert_eq!(f.fighters[1].hp, BRAWLER.max_hp - p.damage);
    assert_eq!(f.projectiles, [None, None], "the shot is spent when it hits");
}

#[test]
fn only_the_slinger_has_a_shot() {
    for c in [&BRAWLER, &DUELIST, &GRAPPLER] {
        assert!(c.projectile.is_none());
        let (_, f) = exchange([c, &BRAWLER], 3000, Action::Special, Action::Idle, c.mv(MoveId::Special).startup as u32 + 2);
        assert_eq!(f.projectiles, [None, None], "{}", c.name);
    }
}

#[test]
fn a_shot_appears_after_startup_and_flies_at_its_speed() {
    let p = SLINGER.projectile.unwrap();
    let startup = SLINGER.mv(MoveId::Special).startup as u32;
    let (_, f) = shot(4000, Action::Idle, startup - 1);
    assert_eq!(f.projectiles[0], None);
    let (_, mut f) = shot(4000, Action::Idle, startup);
    let first = f.projectiles[0].expect("shot is out");
    assert_eq!(first.vx, p.speed);
    assert!(first.x > f.fighters[0].x);
    f.step([None, None]);
    assert_eq!(f.projectiles[0].unwrap().x, first.x + p.speed);
}

#[test]
fn either_block_stops_a_shot_for_chip_damage() {
    let p = SLINGER.projectile.unwrap();
    for block in [Action::BlockHigh, Action::BlockLow] {
        let (events, f) = shot(2000, block, 80);
        assert_eq!(first_hit(&events), Some((MoveId::Special, true, p.chip)), "{:?}", block);
        assert_eq!(f.fighters[1].hp, BRAWLER.max_hp - p.chip);
    }
}

#[test]
fn a_shot_cannot_be_ducked_but_can_be_jumped() {
    let p = SLINGER.projectile.unwrap();
    let (events, _) = shot(2000, Action::Crouch, 80);
    assert_eq!(first_hit(&events), Some((MoveId::Special, false, p.damage)));

    // Jump as the shot arrives: it passes underneath and flies on.
    let startup = SLINGER.mv(MoveId::Special).startup as i32;
    let arrives = startup + 2000 / p.speed;
    let (_, mut f) = shot(2000, Action::Idle, 0);
    let mut events = Vec::new();
    for t in 1..=arrives + 30 {
        let jump = if t == arrives - 12 { Some(Action::Jump) } else { None };
        events.extend(f.step([None, jump]));
    }
    assert_eq!(first_hit(&events), None);
    assert_eq!(f.fighters[1].hp, BRAWLER.max_hp);
    let s = f.projectiles[0].expect("still flying");
    assert!(s.x > f.fighters[1].x, "it went past");
}

#[test]
fn a_shot_fades_at_the_end_of_its_life() {
    let p = SLINGER.projectile.unwrap();
    let mut f = Fight::new(FightConfig::default(), [&SLINGER, &BRAWLER]);
    f.fighters[0].x = 400;
    f.fighters[1].x = 9600;
    f.step([Some(Action::Special), Some(Action::Jump)]);
    let mut seen = 0;
    for _ in 0..200 {
        // The brawler keeps jumping in place; the shot never gets there.
        f.step([None, None]);
        if f.projectiles[0].is_some() {
            seen += 1;
        }
    }
    assert!(seen > 0 && seen <= p.lifetime as i32);
    assert_eq!(f.projectiles[0], None);
    assert_eq!(f.fighters[1].hp, BRAWLER.max_hp);
}

#[test]
fn a_fighter_has_one_shot_out_at_a_time() {
    let total = SLINGER.mv(MoveId::Special).total() as u32;
    let (_, mut f) = shot(6000, Action::Idle, total);
    let first = f.projectiles[0].expect("first shot still flying");
    // A second special while the first is out goes through the motion and
    // fires nothing.
    f.step([Some(Action::Special), None]);
    for _ in 0..SLINGER.mv(MoveId::Special).startup + 1 {
        f.step([None, None]);
    }
    let now = f.projectiles[0].expect("first shot still flying");
    assert_eq!(now.ttl + SLINGER.mv(MoveId::Special).startup + 2, first.ttl);
}

#[test]
fn two_shots_that_meet_cancel_each_other() {
    let mut f = at_gap([&SLINGER, &SLINGER], 3000);
    let mut events = f.step([Some(Action::Special), Some(Action::Special)]);
    let mut both_out = false;
    for _ in 0..80 {
        events.extend(f.step([None, None]));
        both_out |= f.projectiles[0].is_some() && f.projectiles[1].is_some();
    }
    assert!(both_out);
    assert!(events.is_empty(), "{:?}", events);
    assert_eq!(f.projectiles, [None, None]);
    assert_eq!([f.fighters[0].hp, f.fighters[1].hp], [SLINGER.max_hp; 2]);
}

#[test]
fn a_shot_in_flight_is_part_of_the_state_hash() {
    let startup = SLINGER.mv(MoveId::Special).startup as u32;
    let (_, f) = shot(4000, Action::Idle, startup + 3);
    assert!(f.projectiles[0].is_some());
    let mut without = f.clone();
    without.projectiles[0] = None;
    assert_ne!(f.state_hash(), without.state_hash());
    let mut moved = f.clone();
    moved.projectiles[0].as_mut().unwrap().x += 1;
    assert_ne!(f.state_hash(), moved.state_hash());
}

#[test]
fn shots_do_not_carry_over_into_the_next_round() {
    let cfg = FightConfig { intermission_frames: 0, ..FightConfig::default() };
    let mut f = Fight::new(cfg, [&SLINGER, &BRAWLER]);
    f.fighters[0].x = 400;
    f.fighters[1].x = 9600;
    f.fighters[1].hp = 1;
    f.fighters[1].x = 2500;
    let mut events = f.step([Some(Action::Light), None]);
    for _ in 0..60 {
        events.extend(f.step([Some(Action::Special), None]));
        if f.round == 2 {
            break;
        }
    }
    assert_eq!(f.round, 2, "{:?}", events);
    assert_eq!(f.projectiles, [None, None]);
}

#[test]
fn the_snapshot_reports_shots_from_both_points_of_view() {
    let p = SLINGER.projectile.unwrap();
    let mut s = MatchSession::new(FightConfig::default(), ClockConfig::default(), [&SLINGER, &BRAWLER]);
    let before = s.observe(1).to_text();
    assert!(!before.contains("shot"), "{}", before);
    assert_eq!(before.lines().count(), 4);

    s.fight.step([Some(Action::Special), None]);
    for _ in 0..SLINGER.mv(MoveId::Special).startup + 4 {
        s.fight.step([None, None]);
    }
    let seen = s.observe(1);
    let incoming = seen.opp_projectile.expect("the brawler sees it coming");
    assert!(!incoming.passed);
    assert_eq!(incoming.eta, (incoming.gap as u32).div_ceil(p.speed as u32));
    let text = seen.to_text();
    let line = format!("opp shot: gap {}, reaches you in {}f", incoming.gap, incoming.eta);
    assert_eq!(text.lines().nth(4), Some(line.as_str()), "{}", text);
    // The first four lines keep the layout they had before shots existed.
    assert!(text.lines().nth(3).unwrap().starts_with("gap "));

    let mine = s.observe(0);
    assert_eq!(mine.opp_projectile, None);
    let text = mine.to_text();
    assert!(text.contains(&format!("\nyour shot: gap {}, reaches opp in {}f", incoming.gap, incoming.eta)), "{}", text);
}

// ---- every pairing ----

#[test]
fn rules_text_names_the_matchup_and_lists_the_opponents_moves() {
    for a in ALL_CHARACTERS {
        for b in ALL_CHARACTERS {
            let text = rules_text_vs(a, b, 6, 2);
            assert!(text.starts_with(&rules_text(a, 6, 2)));
            if a.name == b.name {
                assert_eq!(text, rules_text(a, 6, 2));
            } else {
                assert!(text.contains(&format!("You are the {} ({} hp). Your opponent is the {} (", a.name, a.max_hp, b.name)));
            }
        }
    }
    let slinger = rules_text(&SLINGER, 6, 2);
    assert!(slinger.contains("- special: fires a shot"), "{}", slinger);
    assert!(rules_text_vs(&BRAWLER, &SLINGER, 6, 2).contains("- special: fires a shot"));
}

#[test]
fn every_pairing_plays_to_a_finish_and_replays_exactly() {
    for a in ALL_CHARACTERS {
        for b in ALL_CHARACTERS {
            for seed in 0..3 {
                let log = bot_match([a, b], seed);
                assert_eq!(log.characters, [a.name, b.name]);
                let again = replay(&log).unwrap();
                assert!(again.is_over(), "{} v {}", a.name, b.name);
                assert_eq!(again.state_hash(), log.final_hash, "{} v {} seed {}", a.name, b.name, seed);
                assert!(log.to_json().contains(&format!("\"characters\": [\"{}\", \"{}\"]", a.name, b.name)));
            }
        }
    }
}

#[test]
fn no_pairing_is_lopsided_for_the_rule_bot() {
    // The README table uses 400 matches and a 45 to 55 band. This is a
    // cheaper guard with a wider band, so a careless change to a number
    // gets noticed without making the test suite slow or flaky.
    for (i, a) in ALL_CHARACTERS.iter().enumerate() {
        for b in &ALL_CHARACTERS[i + 1..] {
            let n = 100;
            let mut points = 0;
            for seed in 0..n {
                let a_side = (seed % 2) as usize;
                let chars = if a_side == 0 { [*a, *b] } else { [*b, *a] };
                match bot_match(chars, seed).winner {
                    Some(w) if w == a_side => points += 2,
                    Some(_) => {}
                    None => points += 1,
                }
            }
            let rate = points as f64 * 50.0 / n as f64;
            assert!((35.0..=65.0).contains(&rate), "{} beats {} {}% of the time", a.name, b.name, rate);
        }
    }
}
