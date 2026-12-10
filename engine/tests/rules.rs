use weight_class_engine::bots::{RandomBot, RuleBot};
use weight_class_engine::replay::replay;
use weight_class_engine::sim::STAGE_W;
use weight_class_engine::{
    run_match, Action, ClockConfig, Decision, Event, Fight, FightConfig, MatchSession, Phase, Status, BRAWLER,
};

fn fight() -> Fight {
    Fight::new(FightConfig::default(), [&BRAWLER, &BRAWLER])
}

/// Two fighters standing `gap` apart, facing each other, mid-stage.
fn at_gap(gap: i32) -> Fight {
    let mut f = fight();
    f.fighters[0].x = 4000;
    f.fighters[1].x = 4000 + 2 * BRAWLER.half_width + gap;
    f
}

/// Fighter 0 does `attack` once while fighter 1 holds `defence`. Returns
/// the hit events and the fight afterwards.
fn exchange(gap: i32, attack: Action, defence: Action) -> (Vec<Event>, Fight) {
    let mut f = at_gap(gap);
    let mut events = f.step([Some(attack), Some(defence)]);
    for _ in 0..80 {
        events.extend(f.step([None, None]));
    }
    (events, f)
}

fn first_hit(events: &[Event]) -> Option<(bool, i32)> {
    events.iter().find_map(|e| match e {
        Event::Hit { attacker: 0, blocked, damage, .. } => Some((*blocked, *damage)),
        _ => None,
    })
}

#[test]
fn light_connects_in_range_and_whiffs_out_of_range() {
    let (events, f) = exchange(500, Action::Light, Action::Idle);
    assert_eq!(first_hit(&events), Some((false, 5)));
    assert_eq!(f.fighters[1].hp, 95);

    let (events, f) = exchange(700, Action::Light, Action::Idle);
    assert_eq!(first_hit(&events), None);
    assert_eq!(f.fighters[1].hp, 100);
}

#[test]
fn an_attack_hits_only_once() {
    let (events, _) = exchange(100, Action::Heavy, Action::Idle);
    let hits = events.iter().filter(|e| matches!(e, Event::Hit { .. })).count();
    assert_eq!(hits, 1);
}

#[test]
fn either_block_stops_a_mid_attack() {
    for block in [Action::BlockHigh, Action::BlockLow] {
        let (events, f) = exchange(300, Action::Heavy, block);
        assert_eq!(first_hit(&events), Some((true, 1)), "{:?}", block);
        assert_eq!(f.fighters[1].hp, 99);
    }
}

#[test]
fn low_kick_beats_high_block_and_loses_to_low_block() {
    let (events, _) = exchange(300, Action::LowKick, Action::BlockHigh);
    assert_eq!(first_hit(&events), Some((false, 7)));
    let (events, _) = exchange(300, Action::LowKick, Action::BlockLow);
    assert_eq!(first_hit(&events), Some((true, 0)));
}

#[test]
fn overhead_beats_low_block_and_loses_to_high_block() {
    let (events, _) = exchange(300, Action::Overhead, Action::BlockLow);
    assert_eq!(first_hit(&events), Some((false, 10)));
    let (events, _) = exchange(300, Action::Overhead, Action::BlockHigh);
    assert_eq!(first_hit(&events), Some((true, 0)));
}

#[test]
fn throw_beats_blocking_but_needs_point_blank_range() {
    let (events, f) = exchange(100, Action::Throw, Action::BlockHigh);
    assert_eq!(first_hit(&events), Some((false, 12)));
    assert_eq!(f.fighters[1].hp, 88);
    let (events, _) = exchange(400, Action::Throw, Action::BlockHigh);
    assert_eq!(first_hit(&events), None);
}

#[test]
fn throw_misses_a_jumping_opponent() {
    let (events, _) = exchange(100, Action::Throw, Action::Jump);
    assert_eq!(first_hit(&events), None);
}

#[test]
fn jumping_avoids_a_low_kick() {
    // The defender is already rising when the kick becomes active.
    let mut f = at_gap(300);
    f.step([None, Some(Action::Jump)]);
    let mut events = f.step([Some(Action::LowKick), None]);
    for _ in 0..40 {
        events.extend(f.step([None, None]));
    }
    assert_eq!(first_hit(&events), None);
}

#[test]
fn a_knocked_down_fighter_cannot_be_hit() {
    let mut f = at_gap(100);
    f.step([Some(Action::Throw), None]);
    for _ in 0..10 {
        f.step([None, None]);
    }
    assert!(matches!(f.fighters[1].status, Status::Knockdown(_)));
    let hp = f.fighters[1].hp;
    f.fighters[0].status = Status::Free;
    f.fighters[1].x = f.fighters[0].x + 2 * BRAWLER.half_width;
    f.fighters[1].kb = 0;
    let mut events = f.step([Some(Action::Light), None]);
    for _ in 0..12 {
        events.extend(f.step([None, None]));
    }
    assert!(events.is_empty());
    assert_eq!(f.fighters[1].hp, hp);
}

#[test]
fn simultaneous_attacks_trade() {
    let mut f = at_gap(300);
    let mut events = f.step([Some(Action::Light), Some(Action::Light)]);
    for _ in 0..20 {
        events.extend(f.step([None, None]));
    }
    assert_eq!(f.fighters[0].hp, 95);
    assert_eq!(f.fighters[1].hp, 95);
}

#[test]
fn an_attack_pressed_during_stun_comes_out_when_the_stun_ends() {
    let mut f = at_gap(300);
    f.step([Some(Action::Light), None]);
    for _ in 0..6 {
        f.step([None, None]);
    }
    assert!(matches!(f.fighters[1].status, Status::Hitstun(_)));
    f.step([None, Some(Action::Light)]);
    assert!(matches!(f.fighters[1].status, Status::Hitstun(_)));
    let mut attacked = false;
    for _ in 0..30 {
        f.step([None, None]);
        attacked |= matches!(f.fighters[1].status, Status::Attack { .. });
    }
    assert!(attacked);
}

#[test]
fn walking_is_held_and_fighters_cannot_walk_through_each_other() {
    let mut f = fight();
    f.step([Some(Action::WalkForward), Some(Action::WalkForward)]);
    for _ in 0..200 {
        f.step([None, None]);
    }
    assert_eq!(f.gap(), 0);
    assert!(f.fighters[0].x < f.fighters[1].x);
}

#[test]
fn fighters_stay_on_the_stage() {
    let mut f = fight();
    f.step([Some(Action::WalkBack), Some(Action::WalkForward)]);
    for _ in 0..400 {
        f.step([None, None]);
    }
    for fighter in &f.fighters {
        assert!(fighter.x >= BRAWLER.half_width && fighter.x <= STAGE_W - BRAWLER.half_width);
    }
    assert_eq!(f.fighters[0].x, BRAWLER.half_width);
    assert_eq!(f.gap(), 0);
}

#[test]
fn a_jump_returns_to_the_ground() {
    let mut f = fight();
    f.step([Some(Action::JumpForward), None]);
    assert!(f.fighters[0].airborne);
    let start = f.fighters[0].x;
    for _ in 0..60 {
        f.step([None, None]);
    }
    assert!(!f.fighters[0].airborne);
    assert_eq!(f.fighters[0].y, 0);
    assert!(f.fighters[0].x > start);
}

#[test]
fn chip_damage_cannot_knock_out() {
    let mut f = at_gap(300);
    f.fighters[1].hp = 1;
    f.step([Some(Action::Heavy), Some(Action::BlockHigh)]);
    for _ in 0..40 {
        f.step([None, None]);
    }
    assert_eq!(f.fighters[1].hp, 1);
    assert_eq!(f.round, 1);
}

#[test]
fn a_knockout_ends_the_round_and_two_rounds_win_the_match() {
    let mut f = fight();
    let mut events = Vec::new();
    for round in 1..=2u8 {
        while f.phase != Phase::Playing {
            f.step([None, None]);
        }
        assert_eq!(f.round, round);
        assert_eq!(f.fighters[1].hp, 100);
        f.fighters[1].hp = 0;
        events.extend(f.step([None, None]));
    }
    assert!(f.is_over());
    assert_eq!(f.winner, Some(Some(0)));
    assert_eq!(f.wins, [2, 0]);
    assert_eq!(events.last(), Some(&Event::MatchEnd { winner: Some(0) }));
}

#[test]
fn a_timeout_goes_to_the_fighter_with_more_health() {
    let mut f = fight();
    f.fighters[0].hp = 40;
    let mut events = Vec::new();
    while f.round == 1 && f.phase == Phase::Playing {
        events.extend(f.step([None, None]));
    }
    assert_eq!(events, vec![Event::RoundEnd { round: 1, winner: Some(1), timeout: true }]);
    assert_eq!(f.wins, [0, 1]);
}

#[test]
fn drawn_rounds_cannot_make_a_match_endless() {
    let mut f = fight();
    for _ in 0..(6 * 61 * 60) {
        f.step([None, None]);
    }
    assert!(f.is_over());
    assert_eq!(f.winner, Some(None));
}

#[test]
fn more_tokens_means_the_action_lands_later() {
    let clock = ClockConfig { base_latency: 6, frames_per_token: 2 };
    let mut s = MatchSession::new(FightConfig::default(), clock, [&BRAWLER, &BRAWLER]);
    s.submit(0, Decision { action: Action::WalkForward, tokens: 1, thinking: None });
    s.submit(1, Decision { action: Action::WalkForward, tokens: 20, thinking: None });
    let start = [s.fight.fighters[0].x, s.fight.fighters[1].x];
    let mut first_move = [None, None];
    for _ in 0..60 {
        s.advance();
        for i in 0..2 {
            if first_move[i].is_none() && s.fight.fighters[i].x != start[i] {
                first_move[i] = Some(s.fight.frame);
            }
        }
    }
    // Delays are 8 and 46 frames; movement shows on the frame after.
    assert_eq!(first_move, [Some(9), Some(47)]);
}

#[test]
fn a_fighter_decides_again_only_after_its_action_lands() {
    let mut s = MatchSession::new(FightConfig::default(), ClockConfig::default(), [&BRAWLER, &BRAWLER]);
    assert!(s.wants_decision(0));
    s.submit(0, Decision::quick(Action::Idle));
    for _ in 0..8 {
        assert!(!s.wants_decision(0));
        s.advance();
    }
    s.advance();
    assert!(s.wants_decision(0));
}

#[test]
fn the_same_bots_always_produce_the_same_fight() {
    let run = |seed: u64| {
        let mut a = RuleBot::new(seed, 1);
        let mut b = RandomBot::new(seed + 100);
        run_match(FightConfig::default(), ClockConfig::default(), [&BRAWLER, &BRAWLER], [&mut a, &mut b])
    };
    let (first, second, other) = (run(7), run(7), run(8));
    assert_eq!(first.final_hash, second.final_hash);
    assert_eq!(first.inputs, second.inputs);
    assert_ne!(first.final_hash, other.final_hash);
}

#[test]
fn replaying_the_recorded_inputs_reproduces_the_fight() {
    for seed in 0..20 {
        let mut a = RuleBot::new(seed, 1);
        let mut b = RuleBot::new(seed + 50, 4);
        let log = run_match(FightConfig::default(), ClockConfig::default(), [&BRAWLER, &BRAWLER], [&mut a, &mut b]);
        let again = replay(&log).unwrap();
        assert!(again.is_over());
        assert_eq!(again.state_hash(), log.final_hash, "seed {}", seed);
        assert_eq!(again.winner, Some(log.winner));
    }
}

#[test]
fn the_text_state_reports_an_incoming_attack() {
    let mut s = MatchSession::new(FightConfig::default(), ClockConfig::default(), [&BRAWLER, &BRAWLER]);
    s.fight.fighters[0].x = 4000;
    s.fight.fighters[1].x = 5000;
    s.fight.step([None, Some(Action::Heavy)]);
    let text = s.observe(0).to_text();
    assert!(text.contains("opp: hp 100 | ground | attack heavy, hits in 12f"), "{}", text);
    assert!(text.contains("gap 400"), "{}", text);
}

#[test]
fn action_names_round_trip() {
    for a in Action::ALL {
        assert_eq!(Action::from_name(a.name()), Some(a));
    }
    assert_eq!(Action::from_name("fireball"), None);
}
