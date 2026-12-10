//! Re-simulating a logged match, and writing a log as JSON for the viewer.

use crate::character::{character_by_name, MoveId};
use crate::runner::MatchLog;
use crate::sim::{Event, Fight};

/// Re-run a match from its recorded inputs. The returned fight is in its
/// final state; its `state_hash` equals `log.final_hash` if the engine is
/// behaving deterministically.
pub fn replay(log: &MatchLog) -> Option<Fight> {
    let chars = [character_by_name(log.characters[0])?, character_by_name(log.characters[1])?];
    let mut fight = Fight::new(log.fight_config.clone(), chars);
    let mut next = 0;
    while !fight.is_over() && fight.frame <= log.total_frames {
        let mut inputs = [None, None];
        while next < log.inputs.len() && log.inputs[next].frame == fight.frame {
            let r = log.inputs[next];
            inputs[r.fighter] = Some(r.action);
            next += 1;
        }
        fight.step(inputs);
    }
    Some(fight)
}

fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn opt_index(v: Option<usize>) -> String {
    match v {
        Some(i) => i.to_string(),
        None => "null".to_string(),
    }
}

fn move_name(mv: MoveId) -> String {
    json_string(mv.name())
}

impl MatchLog {
    /// The whole log as one JSON document.
    pub fn to_json(&self) -> String {
        let c = &self.fight_config;
        let mut s = String::new();
        s.push_str("{\n");
        s.push_str(&format!(
            "  \"characters\": [{}, {}],\n",
            json_string(self.characters[0]),
            json_string(self.characters[1])
        ));
        s.push_str(&format!(
            "  \"fight_config\": {{\"round_frames\": {}, \"rounds_to_win\": {}, \"max_rounds\": {}, \"intermission_frames\": {}, \"start_offset\": {}}},\n",
            c.round_frames, c.rounds_to_win, c.max_rounds, c.intermission_frames, c.start_offset
        ));
        s.push_str(&format!(
            "  \"clock\": {{\"base_latency\": {}, \"frames_per_token\": {}}},\n",
            self.clock.base_latency, self.clock.frames_per_token
        ));
        s.push_str(&format!("  \"winner\": {},\n", opt_index(self.winner)));
        s.push_str(&format!("  \"wins\": [{}, {}],\n", self.wins[0], self.wins[1]));
        s.push_str(&format!("  \"total_frames\": {},\n", self.total_frames));
        s.push_str(&format!("  \"final_hash\": \"{:016x}\",\n", self.final_hash));

        s.push_str("  \"inputs\": [\n");
        for (n, r) in self.inputs.iter().enumerate() {
            s.push_str(&format!(
                "    {{\"frame\": {}, \"fighter\": {}, \"action\": {}}}{}\n",
                r.frame,
                r.fighter,
                json_string(r.action.name()),
                if n + 1 < self.inputs.len() { "," } else { "" }
            ));
        }
        s.push_str("  ],\n");

        s.push_str("  \"decisions\": [\n");
        for (n, d) in self.decisions.iter().enumerate() {
            let thinking = match &d.thinking {
                Some(t) => json_string(t),
                None => "null".to_string(),
            };
            s.push_str(&format!(
                "    {{\"fighter\": {}, \"observed_frame\": {}, \"apply_frame\": {}, \"action\": {}, \"tokens\": {}, \"thinking\": {}}}{}\n",
                d.fighter,
                d.observed_frame,
                d.apply_frame,
                json_string(d.action.name()),
                d.tokens,
                thinking,
                if n + 1 < self.decisions.len() { "," } else { "" }
            ));
        }
        s.push_str("  ],\n");

        s.push_str("  \"events\": [\n");
        for (n, (frame, e)) in self.events.iter().enumerate() {
            let body = match e {
                Event::Hit { attacker, mv, blocked, damage } => format!(
                    "\"type\": \"hit\", \"attacker\": {}, \"move\": {}, \"blocked\": {}, \"damage\": {}",
                    attacker,
                    move_name(*mv),
                    blocked,
                    damage
                ),
                Event::RoundEnd { round, winner, timeout } => format!(
                    "\"type\": \"round_end\", \"round\": {}, \"winner\": {}, \"timeout\": {}",
                    round,
                    opt_index(*winner),
                    timeout
                ),
                Event::MatchEnd { winner } => {
                    format!("\"type\": \"match_end\", \"winner\": {}", opt_index(*winner))
                }
            };
            s.push_str(&format!(
                "    {{\"frame\": {}, {}}}{}\n",
                frame,
                body,
                if n + 1 < self.events.len() { "," } else { "" }
            ));
        }
        s.push_str("  ]\n}\n");
        s
    }
}
