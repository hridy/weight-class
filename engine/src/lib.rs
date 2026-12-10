//! Deterministic fighting-game simulation for LLM-controlled fighters.
//!
//! Everything is integer maths, so the same inputs give the same fight on
//! any machine (and in WebAssembly). The crate has no dependencies.
//!
//! Layers, from the bottom up:
//! - [`character`]: move and character data.
//! - [`sim`]: the frame-by-frame fight (`Fight::step`).
//! - [`obs`]: the text snapshot a model reads.
//! - [`runner`]: the token clock, which turns "tokens generated" into
//!   reaction delay, plus the match log.
//! - [`bots`]: scripted controllers for testing.
//! - [`replay`]: re-simulate a logged match, and write the log as JSON.

pub mod action;
pub mod bots;
pub mod character;
pub mod json;
pub mod obs;
pub mod replay;
pub mod rng;
pub mod runner;
pub mod sim;

pub use action::Action;
pub use character::{
    character_by_name, CharacterDef, Guard, MoveDef, MoveId, ProjectileDef, ALL_CHARACTERS, BRAWLER, DUELIST, GRAPPLER,
    SLINGER,
};
pub use obs::{observe, rules_text, rules_text_vs, Observation};
pub use runner::{run_match, ClockConfig, Controller, Decision, MatchLog, MatchSession};
pub use sim::{Event, Fight, FightConfig, Fighter, Phase, Projectile, Stance, Status};
