use crate::{ClientError, Connection, FollowError};

/// Called on the [`Link`](super::Link)'s own thread each time it connects.
pub trait Connect: Send + 'static {
    /// Read of the hub as it connects, such as its status, and handed to the app.
    type With: Send + 'static;
    type Failure: Clone + Send + 'static;

    /// Blocks until it has connected or can't.
    fn connect(&mut self) -> Result<(Connection, Self::With), Refused<Self::Failure>>;

    fn lost(&self, lost: &Lost) -> Self::Failure;
}

pub struct Refused<F> {
    pub failure: F,
    /// False for what only a person can fix, so no other try comes until the link is asked to connect again.
    pub again: bool,
    pub(super) unauthorized: bool,
}

impl<F> Refused<F> {
    pub fn by(error: &ClientError, failure: F) -> Self {
        Refused { failure, again: !error.needs_a_person(), unauthorized: error.is_unauthorized() }
    }

    pub fn for_a_person(failure: F) -> Self {
        Refused { failure, again: false, unauthorized: false }
    }

    pub fn retrying(failure: F) -> Self {
        Refused { failure, again: true, unauthorized: false }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Lost {
    #[error(transparent)]
    Following(FollowError),
    #[error(transparent)]
    Application(ClientError),
    /// Catching up can fail with nothing to say, such as when the connection drops part way, so taking too long counts
    /// as failing.
    #[error("the hub didn't send its records")]
    CatchingUp,
    #[error("couldn't start connecting to the hub: {0}")]
    Unstarted(std::io::Error),
}

impl Lost {
    pub(super) fn refusal<F>(&self, failure: F) -> Refused<F> {
        match self {
            Lost::Application(error) | Lost::Following(FollowError::Following(error) | FollowError::Asked(error)) => {
                Refused::by(error, failure)
            }
            Lost::CatchingUp => Refused::retrying(failure),
            Lost::Unstarted(_) => Refused::for_a_person(failure),
        }
    }
}
