use public_address::Refusal;

/// Why a request got no further.
#[derive(Debug)]
pub enum Stopped {
    Refused(Refusal),
    Failed(anyhow::Error),
}

impl From<Refusal> for Stopped {
    fn from(why: Refusal) -> Self {
        Self::Refused(why)
    }
}

impl From<anyhow::Error> for Stopped {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed(error)
    }
}
