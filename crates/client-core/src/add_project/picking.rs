use super::{AddProject, Ask};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Next,
    Previous,
}

/// `at` is the row, for a view to keep in sight. `more` is the next page, once the pick reaches the last row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stepped {
    pub at: usize,
    pub more: Option<Ask>,
}

impl AddProject {
    /// As picking the row does, it empties the address. With nothing picked, the next row is the first and there's no
    /// previous one. It stops at either end, and returns `None` with no row to pick.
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
