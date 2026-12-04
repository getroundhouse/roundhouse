use std::sync::atomic::{AtomicU8, Ordering};

/// It belongs to the device, so it's chosen once for the whole process, as the app starts and before anything is drawn,
/// with [`Reach::choose`], and is `Desk` until then. It's kept for the process rather than in the app because a size
/// becomes a length where there's no app to ask, as in `.h(look::RowSize::Regular.height())`. So a process draws for
/// one reach: the desktop app and its tests `Desk`, and the iOS app and its tests `Handheld`. *Unconfirmed.*
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    Desk,
    Handheld,
}

static CHOSEN: AtomicU8 = AtomicU8::new(Reach::Desk.code());

impl Reach {
    #[cfg(test)]
    pub(crate) const ALL: [Reach; 2] = [Reach::Desk, Reach::Handheld];

    pub fn now() -> Reach {
        if CHOSEN.load(Ordering::Relaxed) == Reach::Handheld.code() { Reach::Handheld } else { Reach::Desk }
    }

    /// The app calls it once, before [`crate::apply`], which gives the kit's theme the reach's rem.
    pub fn choose(self) {
        CHOSEN.store(self.code(), Ordering::Relaxed);
    }

    const fn code(self) -> u8 {
        match self {
            Reach::Desk => 0,
            Reach::Handheld => 1,
        }
    }
}
