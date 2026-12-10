use crate::character::MoveId;

/// Everything a model can choose. The names are the exact strings a model
/// outputs (constrained decoding picks one of these).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Idle,
    WalkForward,
    WalkBack,
    Crouch,
    Jump,
    JumpForward,
    JumpBack,
    BlockHigh,
    BlockLow,
    Light,
    Heavy,
    LowKick,
    Overhead,
    Throw,
    Special,
}

impl Action {
    pub const ALL: [Action; 15] = [
        Action::Idle,
        Action::WalkForward,
        Action::WalkBack,
        Action::Crouch,
        Action::Jump,
        Action::JumpForward,
        Action::JumpBack,
        Action::BlockHigh,
        Action::BlockLow,
        Action::Light,
        Action::Heavy,
        Action::LowKick,
        Action::Overhead,
        Action::Throw,
        Action::Special,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Action::Idle => "idle",
            Action::WalkForward => "walk_forward",
            Action::WalkBack => "walk_back",
            Action::Crouch => "crouch",
            Action::Jump => "jump",
            Action::JumpForward => "jump_forward",
            Action::JumpBack => "jump_back",
            Action::BlockHigh => "block_high",
            Action::BlockLow => "block_low",
            Action::Light => "light",
            Action::Heavy => "heavy",
            Action::LowKick => "low_kick",
            Action::Overhead => "overhead",
            Action::Throw => "throw",
            Action::Special => "special",
        }
    }

    pub fn from_name(s: &str) -> Option<Action> {
        Action::ALL.iter().copied().find(|a| a.name() == s)
    }

    /// The ground move this action starts, if it is an attack.
    pub fn attack(self) -> Option<MoveId> {
        match self {
            Action::Light => Some(MoveId::Light),
            Action::Heavy => Some(MoveId::Heavy),
            Action::LowKick => Some(MoveId::LowKick),
            Action::Overhead => Some(MoveId::Overhead),
            Action::Throw => Some(MoveId::Throw),
            Action::Special => Some(MoveId::Special),
            _ => None,
        }
    }

    pub fn is_jump(self) -> bool {
        matches!(self, Action::Jump | Action::JumpForward | Action::JumpBack)
    }

    /// One-shot actions fire once, at the first frame the fighter is able to
    /// act. Everything else is held until the next decision arrives.
    pub fn is_one_shot(self) -> bool {
        self.attack().is_some() || self.is_jump()
    }
}
