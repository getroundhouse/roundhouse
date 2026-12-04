use std::sync::Arc;

use parking_lot::{Condvar, Mutex};

/// While it's held, the list of the hub's records that follows a `Subscribe` reply waits until it's let go. Every clone
/// shares it, so a test keeps one before the hub is given the world.
#[derive(Clone, Default)]
pub struct HeldList(Arc<Held>);

#[derive(Default)]
struct Held {
    state: Mutex<State>,
    let_go: Condvar,
}

#[derive(Default)]
struct State {
    holding: bool,
    held: usize,
}

impl HeldList {
    pub fn hold(&self) {
        self.0.state.lock().holding = true;
    }

    pub fn let_go(&self) {
        self.0.state.lock().holding = false;
        self.0.let_go.notify_all();
    }

    pub fn held(&self) -> usize {
        self.0.state.lock().held
    }

    /// A list sent now counts as held until it's let go.
    pub(super) fn holds_back(&self) -> bool {
        let mut state = self.0.state.lock();
        state.held += usize::from(state.holding);
        state.holding
    }

    pub(super) fn wait(&self) {
        let mut state = self.0.state.lock();
        while state.holding {
            self.0.let_go.wait(&mut state);
        }
        state.held = state.held.saturating_sub(1);
    }
}

/// Once it's armed, the next read of a file the hub keeps closes its connection, and the world's [`HeldList`] holds
/// back the list on the next connection. Every clone shares it.
#[derive(Clone, Default)]
pub struct HangsUp(Arc<std::sync::atomic::AtomicBool>);

impl HangsUp {
    pub fn arm(&self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(super) fn now(&self) -> bool {
        self.0.swap(false, std::sync::atomic::Ordering::SeqCst)
    }
}
