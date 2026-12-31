//! How far a database's update has got, over every migration it still has to run.

use super::migration::Migration;

/// The weight of a migration that reads whole tables, next to one that doesn't. Only the slow ones can say how far
/// they've got, so nearly all of the percentage is theirs.
const WALK: u64 = 100;

/// Tells a percentage as it changes. It never falls.
pub(crate) struct Progress<'a> {
    tell: &'a mut dyn FnMut(u8),
    told: Option<u8>,
    ran: u64,
    running: u64,
    all: u64,
}

impl<'a> Progress<'a> {
    pub(super) fn over(migrations: &[Migration], tell: &'a mut dyn FnMut(u8)) -> Self {
        Self { tell, told: None, ran: 0, running: 0, all: migrations.iter().map(weight).sum() }
    }

    pub(super) fn starts(&mut self, migration: &Migration) {
        self.ran += self.running;
        self.running = weight(migration);
    }

    /// How much of the running migration is done. It can be called for every row.
    pub(crate) fn at(&mut self, done: u64, of: u64) {
        let within = (self.running * 100 * done.min(of)).checked_div(of).unwrap_or(0);
        let percent = (self.ran * 100 + within).checked_div(self.all).unwrap_or(100);
        let percent = u8::try_from(percent).unwrap_or(100);
        if self.told.is_none_or(|told| told < percent) {
            self.told = Some(percent);
            (self.tell)(percent);
        }
    }
}

fn weight(migration: &Migration) -> u64 {
    match migration {
        Migration::Sql(_) | Migration::Rust(_) => 1,
        Migration::Walk(_) => WALK,
    }
}
