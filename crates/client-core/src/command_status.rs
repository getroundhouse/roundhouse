/// Where a change asked of the hub has got to. A finished one goes back to idle, since the hub sends out what changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CommandStatus {
    #[default]
    Idle,
    Waiting,
    /// What to tell the person.
    Failed(String),
}

impl CommandStatus {
    pub fn is_waiting(&self) -> bool {
        *self == Self::Waiting
    }

    pub fn failure(&self) -> Option<&str> {
        match self {
            Self::Failed(why) => Some(why),
            Self::Idle | Self::Waiting => None,
        }
    }
}
