//! Moving the pick through the list a row at a time, as a client's keys do.

use super::{AddProject, Ask};

/// Which way the pick moves through the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Next,
    Previous,
}

/// Where the pick moved to: its row, by its place in the list, for a view to keep in sight, and the next page to ask
/// for, once the pick has moved on to the last row and the hub has more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stepped {
    pub at: usize,
    pub more: Option<Ask>,
}

impl AddProject {
    /// Moves the pick a row `toward` the list's end or its start, as picking that row does, so it empties the address.
    /// With nothing picked, the next row is the first, and there's no previous one. It stays on the first or last row
    /// rather than going past it. `None`, changing nothing, with no row to pick.
    pub fn step(&mut self, toward: Toward) -> Option<Stepped> {
        let repositories = self.listed().repositories();
        let last = repositories.len().checked_sub(1)?;
        let now = self.chosen().and_then(|id| repositories.iter().position(|seen| &seen.id == id));
        let at = match (toward, now) {
            (Toward::Next, None) => 0,
            (Toward::Next, Some(at)) => (at + 1).min(last),
            (Toward::Previous, None) => return None,
            (Toward::Previous, Some(at)) => at.saturating_sub(1),
        };
        let id = repositories.get(at)?.id.clone();
        self.choose(id);
        let more = if toward == Toward::Next && at == last { self.more() } else { None };
        Some(Stepped { at, more })
    }
}
