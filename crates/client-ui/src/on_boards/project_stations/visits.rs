use crate::Station;

/// Two workspaces named after Sants share a pin but have different places in the sequence.
pub(super) const VISITS: [(&str, &str); 8] = [
    ("shinjuku", "Nov 18"),
    ("redfern", "Nov 21"),
    ("egmore", "Nov 24"),
    ("sants", "Nov 27"),
    ("finse", "Dec 1"),
    ("bonaventure", "Dec 4"),
    ("retiro", "Dec 8"),
    ("sants-2", "Dec 12"),
];

pub(super) const LAST: usize = VISITS.len() - 1;
pub(super) const FIRST_SANTS: usize = 3;

#[expect(clippy::expect_used, reason = "a missing station would invalidate the board's fixture")]
pub(super) fn station(index: usize) -> Station {
    Station::for_workspace(VISITS[index].0).expect("a workspace in the project stations fixture")
}

pub(super) type Location = (f32, f32);

pub(super) fn location(index: usize) -> Location {
    let s = station(index);
    (s.latitude, s.longitude)
}

#[derive(Clone, Copy)]
pub(super) struct Visit {
    pub from: usize,
    pub to: usize,
    pub progress: f32,
    pub beat: f32,
}

impl Visit {
    pub(super) fn still() -> Self {
        Self { from: LAST, to: LAST, progress: 1.0, beat: 0.25 }
    }

    pub(super) fn at(self) -> usize {
        if self.progress < 0.5 { self.from } else { self.to }
    }
}
