//! The token clock and the match loop.
//!
//! Each fighter runs its own loop: see the state, decide, and have the
//! action land some frames later. The delay is `base_latency` plus
//! `frames_per_token` for every token the model generated, so thinking
//! longer means reacting slower. The game keeps running in the meantime.
//!
//! `MatchSession` is the step-at-a-time form, for drivers that call a model
//! between frames. `run_match` wraps it for in-process controllers.

use crate::action::Action;
use crate::character::CharacterDef;
use crate::obs::{observe, Observation};
use crate::sim::{Event, Fight, FightConfig, Phase};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockConfig {
    /// Frames every decision costs, however short.
    pub base_latency: u32,
    /// Extra frames per generated token.
    pub frames_per_token: u32,
}

impl Default for ClockConfig {
    fn default() -> Self {
        ClockConfig { base_latency: 6, frames_per_token: 2 }
    }
}

impl ClockConfig {
    pub fn delay(&self, tokens: u32) -> u32 {
        (self.base_latency + self.frames_per_token * tokens).max(1)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub action: Action,
    /// Total tokens the model generated for this decision, thinking included.
    pub tokens: u32,
    /// The model's reasoning text, if any. Shown in replays.
    pub thinking: Option<String>,
}

impl Decision {
    pub fn quick(action: Action) -> Decision {
        Decision { action, tokens: 1, thinking: None }
    }
}

pub trait Controller {
    fn decide(&mut self, obs: &Observation) -> Decision;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionRecord {
    pub fighter: usize,
    /// Frame on which the fighter saw the state.
    pub observed_frame: u32,
    /// Frame on which the action was due to take effect.
    pub apply_frame: u32,
    pub action: Action,
    pub tokens: u32,
    pub thinking: Option<String>,
}

/// An action as it actually entered the simulation. Replaying these in
/// order reproduces the fight exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputRecord {
    pub frame: u32,
    pub fighter: usize,
    pub action: Action,
}

#[derive(Clone, Debug)]
pub struct MatchLog {
    pub characters: [&'static str; 2],
    pub fight_config: FightConfig,
    pub clock: ClockConfig,
    pub decisions: Vec<DecisionRecord>,
    pub inputs: Vec<InputRecord>,
    pub events: Vec<(u32, Event)>,
    /// `None` for a draw.
    pub winner: Option<usize>,
    pub wins: [u8; 2],
    pub total_frames: u32,
    pub final_hash: u64,
}

#[derive(Clone, Debug)]
struct Pending {
    apply_frame: u32,
    action: Action,
}

const HISTORY: usize = 3;

pub struct MatchSession {
    pub fight: Fight,
    pub clock: ClockConfig,
    pending: [Option<Pending>; 2],
    history: [Vec<Action>; 2],
    decisions: Vec<DecisionRecord>,
    inputs: Vec<InputRecord>,
    events: Vec<(u32, Event)>,
}

impl MatchSession {
    pub fn new(cfg: FightConfig, clock: ClockConfig, chars: [&'static CharacterDef; 2]) -> MatchSession {
        MatchSession {
            fight: Fight::new(cfg, chars),
            clock,
            pending: [None, None],
            history: [Vec::new(), Vec::new()],
            decisions: Vec::new(),
            inputs: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn is_over(&self) -> bool {
        self.fight.is_over()
    }

    /// True when fighter `i` is free to look at the state and decide again.
    pub fn wants_decision(&self, i: usize) -> bool {
        self.fight.phase == Phase::Playing && self.pending[i].is_none()
    }

    pub fn observe(&self, i: usize) -> Observation {
        observe(&self.fight, i, &self.history[i])
    }

    /// Hand in fighter `i`'s decision, made from the current state. It will
    /// take effect after the token-clock delay.
    pub fn submit(&mut self, i: usize, d: Decision) {
        let now = self.fight.frame;
        let apply_frame = now + self.clock.delay(d.tokens);
        self.pending[i] = Some(Pending { apply_frame, action: d.action });
        self.decisions.push(DecisionRecord {
            fighter: i,
            observed_frame: now,
            apply_frame,
            action: d.action,
            tokens: d.tokens,
            thinking: d.thinking,
        });
    }

    /// Advance the fight by one frame.
    pub fn advance(&mut self) -> Vec<Event> {
        let frame = self.fight.frame;
        let mut inputs = [None, None];
        if self.fight.phase == Phase::Playing {
            for i in 0..2 {
                let due = matches!(&self.pending[i], Some(p) if p.apply_frame <= frame);
                if due {
                    let p = self.pending[i].take().unwrap();
                    inputs[i] = Some(p.action);
                    self.inputs.push(InputRecord { frame, fighter: i, action: p.action });
                    self.history[i].push(p.action);
                    if self.history[i].len() > HISTORY {
                        self.history[i].remove(0);
                    }
                }
            }
        }
        let events = self.fight.step(inputs);
        if self.fight.phase != Phase::Playing {
            // A round just ended: decisions made for it are void.
            self.pending = [None, None];
            self.history = [Vec::new(), Vec::new()];
        }
        for e in &events {
            self.events.push((self.fight.frame, e.clone()));
        }
        events
    }

    pub fn into_log(self) -> MatchLog {
        MatchLog {
            characters: [self.fight.chars[0].name, self.fight.chars[1].name],
            fight_config: self.fight.cfg.clone(),
            clock: self.clock,
            decisions: self.decisions,
            inputs: self.inputs,
            events: self.events,
            winner: self.fight.winner.flatten(),
            wins: self.fight.wins,
            total_frames: self.fight.frame,
            final_hash: self.fight.state_hash(),
        }
    }
}

/// Run a whole match between two in-process controllers.
pub fn run_match(
    cfg: FightConfig,
    clock: ClockConfig,
    chars: [&'static CharacterDef; 2],
    controllers: [&mut dyn Controller; 2],
) -> MatchLog {
    let mut session = MatchSession::new(cfg, clock, chars);
    let [c0, c1] = controllers;
    while !session.is_over() {
        if session.wants_decision(0) {
            let d = c0.decide(&session.observe(0));
            session.submit(0, d);
        }
        if session.wants_decision(1) {
            let d = c1.decide(&session.observe(1));
            session.submit(1, d);
        }
        session.advance();
    }
    session.into_log()
}
