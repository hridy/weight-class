//! Scripted controllers. They exist to exercise the engine and to give
//! models something to fight and learn from; they are not meant to be good.

use crate::action::Action;
use crate::character::MoveId;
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
/// recoveries, walks into range and mixes its attacks.
///
/// `tokens` is how many tokens it "generates" per decision, which lets the
/// same brain be run fast or slow to see what the token clock does.
pub struct RuleBot {
    rng: Rng,
    pub tokens: u32,
}

impl RuleBot {
    pub fn new(seed: u64, tokens: u32) -> RuleBot {
        RuleBot { rng: Rng::new(seed), tokens }
    }

    fn pick(&mut self, o: &Observation) -> Action {
        let r = self.rng.below(100);
        let gap = o.gap;

        if let SeenState::Attack { mv, phase } = o.opp.state {
            match phase {
                MovePhase::Startup(_) | MovePhase::Active if gap <= 1400 => {
                    return match mv {
                        MoveId::LowKick => Action::BlockLow,
                        MoveId::Throw => {
                            if r < 50 {
                                Action::Jump
                            } else {
                                Action::Light
                            }
                        }
                        _ => Action::BlockHigh,
                    };
                }
                MovePhase::Recovery(n) if n >= 8 => {
                    if gap <= 600 {
                        return if n >= 16 { Action::Heavy } else { Action::Light };
                    }
                    if gap <= 850 && n >= 16 {
                        return Action::Heavy;
                    }
                }
                _ => {}
            }
        }

        if o.opp.state == SeenState::Knockdown {
            return if gap > 500 { Action::WalkForward } else { Action::BlockHigh };
        }
        if o.opp.airborne && gap < 900 {
            return if r < 70 { Action::BlockHigh } else { Action::Heavy };
        }

        if gap > 850 {
            return match r {
                0..=9 => Action::JumpForward,
                10..=14 if gap < 1500 => Action::Special,
                15..=24 => Action::BlockHigh,
                _ => Action::WalkForward,
            };
        }
        if gap > 550 {
            return match r {
                0..=34 => Action::Heavy,
                35..=54 => Action::LowKick,
                55..=64 => Action::Overhead,
                65..=79 => Action::BlockHigh,
                _ => Action::WalkForward,
            };
        }
        if o.opp.blocking.is_some() && gap <= 250 && r < 60 {
            return Action::Throw;
        }
        match r {
            0..=29 => Action::Light,
            30..=49 => Action::LowKick,
            50..=59 if gap <= 250 => Action::Throw,
            50..=59 => Action::WalkForward,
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
