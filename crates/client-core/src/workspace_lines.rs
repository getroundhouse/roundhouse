//! `docs/spec/sidebar.md` and `docs/spec/home.md` have the rules.

use protocol::model::{LineCounts, Observed, WorkspaceStatus};
use written_counts::whole;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub added: usize,
    pub removed: usize,
    /// Read at some time rather than kept current, so it's drawn fainter.
    pub as_last_read: bool,
}

impl Drawn {
    /// The counts in words, for assistive apps, which read no colour: `12 lines added and 3 removed`, leaving out a
    /// side that's none.
    pub fn said(&self) -> String {
        let lines = |count| if count == 1 { "line" } else { "lines" };
        let said = match (self.added, self.removed) {
            (added, 0) => format!("{} {} added", whole(added), lines(added)),
            (0, removed) => format!("{} {} removed", whole(removed), lines(removed)),
            (added, removed) => format!("{} {} added and {} removed", whole(added), lines(added), whole(removed)),
        };
        if self.as_last_read { format!("{said}, as last read") } else { said }
    }
}

/// `None` while they're not known, with no changes, or for a workspace that isn't ready, whose worktree is on its way
/// or gone.
pub fn drawn(status: WorkspaceStatus, lines: &Observed<LineCounts>) -> Option<Drawn> {
    let (counts, as_last_read) = match lines {
        Observed::Current { value } => (value, false),
        Observed::AsOf { value, .. } => (value, true),
        Observed::NotKnown | Observed::Unknown => return None,
    };
    let ready = match status {
        WorkspaceStatus::Ready => true,
        WorkspaceStatus::Creating
        | WorkspaceStatus::Archiving
        | WorkspaceStatus::Archived
        | WorkspaceStatus::Restoring
        | WorkspaceStatus::Unknown => false,
    };
    let drawn = Drawn { added: counted(counts.added), removed: counted(counts.removed), as_last_read };
    (ready && (drawn.added > 0 || drawn.removed > 0)).then_some(drawn)
}

/// `usize` is 64 bits on every platform a client runs on, so it never saturates.
pub fn counted(count: u64) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use protocol::model::{LineCounts, Observed, WorkspaceStatus};

    use super::{Drawn, drawn};

    #[test]
    fn lines_say_what_they_are_in_words() {
        let said = |added, removed, as_last_read| Drawn { added, removed, as_last_read }.said();

        assert_eq!(said(12, 3, false), "12 lines added and 3 removed");
        assert_eq!(said(1, 1, false), "1 line added and 1 removed");
        assert_eq!(said(40, 0, false), "40 lines added");
        assert_eq!(said(0, 1, false), "1 line removed");
        assert_eq!(said(37_412, 0, true), "37,412 lines added, as last read");
    }

    #[spec_link::spec("home.md", "a-row-shows-where-its-workspace-stands-as-its-row-in-the-sidebar-does")]
    #[spec_link::spec("sidebar/rows.md", "a-workspace-s-row-shows-how-many-lines-it-has-added-and-removed")]
    #[test]
    fn lines_are_drawn_only_once_known_in_a_workspace_that_is_ready_and_has_changes() {
        let counts = LineCounts { added: 12, removed: 3 };
        let current = Observed::Current { value: counts };
        let as_of = Observed::AsOf { value: counts, as_of_ms: 1_000 };
        let drawn_as = |as_last_read| Some(Drawn { added: 12, removed: 3, as_last_read });
        let none = Observed::Current { value: LineCounts::default() };
        let one_sided = Observed::Current { value: LineCounts { added: 0, removed: 7 } };

        assert_eq!(drawn(WorkspaceStatus::Ready, &current), drawn_as(false));
        assert_eq!(drawn(WorkspaceStatus::Ready, &as_of), drawn_as(true), "fainter, as last read");
        assert_eq!(drawn(WorkspaceStatus::Ready, &Observed::NotKnown), None);
        assert_eq!(drawn(WorkspaceStatus::Ready, &Observed::Unknown), None, "as not known");
        assert_eq!(drawn(WorkspaceStatus::Ready, &none), None, "no side to draw");
        let only_removed = Some(Drawn { added: 0, removed: 7, as_last_read: false });
        assert_eq!(drawn(WorkspaceStatus::Ready, &one_sided), only_removed);
        for status in [
            WorkspaceStatus::Creating,
            WorkspaceStatus::Archiving,
            WorkspaceStatus::Archived,
            WorkspaceStatus::Restoring,
            WorkspaceStatus::Unknown,
        ] {
            assert_eq!(drawn(status, &current), None, "{status:?}");
        }
    }
}
