/// `F` is its [`Connect`](super::Connect)'s failure, saying why it isn't connected.
#[derive(Clone)]
pub enum LinkState<F> {
    /// A try the link makes by itself after a failure holds that failure, which an app can go on showing so it doesn't
    /// flash between the two. A try that was asked for, or that follows a connection going, holds none.
    Connecting(Option<F>),
    CatchingUp,
    Ready,
    Waiting(F),
    /// Failed in a way only a person can fix, so no try comes until the link is asked to connect again.
    Stopped(F),
}

impl<F> LinkState<F> {
    pub fn is_ready(&self) -> bool {
        matches!(self, LinkState::Ready)
    }

    /// Whether or not it has caught up.
    pub fn is_connected(&self) -> bool {
        matches!(self, LinkState::Ready | LinkState::CatchingUp)
    }
}
