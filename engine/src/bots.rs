//! Scripted controllers. They exist to exercise the engine and to give
//! models something to fight and learn from; they are not meant to be good.

use crate::action::Action;
use crate::character::{CharacterDef, Guard, MoveId, BRAWLER};
use crate::obs::{MovePhase, Observation, SeenState};
use crate::rng::Rng;
use crate::runner::{Controller, Decision};

/// Picks any action at random.
pub struct RandomBot {
    rng: Rng,
}

impl RandomBot {
    pub fn new(seed: u64) -> RandomBot {
        RandomBot { rng: Rng::new(seed) }
    }
}

impl Controller for RandomBot {
    fn decide(&mut self, _obs: &Observation) -> Decision {
        let a = Action::ALL[self.rng.below(Action::ALL.len() as u32) as usize];
        Decision::quick(a)
    }
}

/// A simple reactive fighter: blocks what it sees coming, punishes long
/// recoveries, walks into range and mixes its attacks. It reads its
/// distances from the two characters' move data, so the same script plays
/// any character against any other.
///
/// `tokens` is how many tokens it "generates" per decision, which lets the
/// same brain be run fast or slow to see what the token clock does.
pub struct RuleBot {
    rng: Rng,
    pub tokens: u32,
    me: &'static CharacterDef,
    opp: &'static CharacterDef,
}

impl RuleBot {
    /// A brawler fighting a brawler.
    pub fn new(seed: u64, tokens: u32) -> RuleBot {
        RuleBot::for_matchup(seed, tokens, &BRAWLER, &BRAWLER)
    }

    pub fn for_matchup(seed: u64, tokens: u32, me: &'static CharacterDef, opp: &'static CharacterDef) -> RuleBot {
        RuleBot { rng: Rng::new(seed), tokens, me, opp }
    }

    fn pick(&mut self, o: &Observation) -> Action {
        let r = self.rng.below(100);
        let gap = o.gap;
        let jab = self.me.mv(MoveId::Light).range;
        let heavy = self.me.mv(MoveId::Heavy);
        let poke = heavy.range;
        let grab = self.me.mv(MoveId::Throw).range;
        // How long an opening must be before a move is worth starting.
        let light_window = self.me.mv(MoveId::Light).startup + 3;
        let heavy_window = heavy.startup + 3;
        // Inside this gap an opponent's attack is taken seriously.
        let threat = self.opp.mv(MoveId::Heavy).range + 550;

        // A shot on its way: block it late, or sometimes jump it early.
        if let Some(p) = o.opp_projectile {
            if !p.passed && !o.you.airborne {
                if p.eta <= 17 {
                    return Action::BlockHigh;
                }
                if p.eta <= 26 && r < 35 {
                    return Action::JumpForward;
                }
            }
        }

        if let SeenState::Attack { mv, phase } = o.opp.state {
            let m = self.opp.mv(mv);
            let fires = mv == MoveId::Special && self.opp.projectile.is_some();
            // A shot fired from close up arrives too soon to block on sight.
            if let (true, MovePhase::Startup(_), Some(p)) = (fires, phase, self.opp.projectile) {
                if gap <= p.speed * 9 {
                    return Action::BlockHigh;
                }
            }
            match phase {
                MovePhase::Startup(_) | MovePhase::Active if !fires && gap <= threat.max(m.reach() + 100) => {
                    return match m.guard {
                        Guard::Low => Action::BlockLow,
                        Guard::Throw => {
                            if r < 50 {
                                Action::Jump
                            } else {
                                Action::Light
                            }
                        }
                        _ => Action::BlockHigh,
                    };
                }
                MovePhase::Recovery(n) if n >= light_window => {
                    if gap <= jab {
                        return if n >= heavy_window { Action::Heavy } else { Action::Light };
                    }
                    if gap <= poke && n >= heavy_window {
                        return Action::Heavy;
                    }
                }
                _ => {}
            }
        }

        if o.opp.state == SeenState::Knockdown {
            return if gap > jab - 100 { Action::WalkForward } else { Action::BlockHigh };
        }
        if o.opp.airborne && gap < poke + 50 {
            return if r < 70 { Action::BlockHigh } else { Action::Heavy };
        }

        // A ranged character keeps its distance and shoots.
        let ranged = self.me.projectile.is_some();
        if ranged && gap > poke {
            let cornered = o.you.wall_behind < 600;
            if o.your_projectile.is_none() {
                return match r {
                    0..=69 => Action::Special,
                    70..=84 if !cornered => Action::WalkBack,
                    _ => Action::BlockHigh,
                };
            }
            return match r {
                0..=54 if !cornered => Action::WalkBack,
                0..=79 => Action::BlockHigh,
                _ => Action::Idle,
            };
        }
        // Up close it would rather make room than trade.
        let step = if ranged && o.you.wall_behind >= 600 { Action::JumpBack } else { Action::WalkForward };

        if gap > poke {
            let lunge = self.me.mv(MoveId::Special).reach() - 260;
            return match r {
                0..=9 => Action::JumpForward,
                10..=14 if gap < lunge => Action::Special,
                15..=24 => Action::BlockHigh,
                _ => Action::WalkForward,
            };
        }
        if gap > jab - 50 {
            return match r {
                0..=34 => Action::Heavy,
                35..=54 => Action::LowKick,
                55..=64 => Action::Overhead,
                65..=79 => Action::BlockHigh,
                _ => step,
            };
        }
        if o.opp.blocking.is_some() && gap <= grab && r < 60 {
            return Action::Throw;
        }
        match r {
            0..=29 => Action::Light,
            30..=49 => Action::LowKick,
            50..=59 if gap <= grab => Action::Throw,
            50..=59 => step,
            60..=69 => Action::Overhead,
            70..=84 => Action::BlockHigh,
            85..=92 => Action::BlockLow,
            _ => Action::WalkBack,
        }
    }
}

impl Controller for RuleBot {
    fn decide(&mut self, obs: &Observation) -> Decision {
        let action = self.pick(obs);
        Decision { action, tokens: self.tokens, thinking: None }
    }
}
