use std::path::PathBuf;

use super::TestDaemon;

mod stand_in;
pub(crate) use stand_in::{LOGGED_IN_AS, LOGGED_IN_WITH, StandInGh};
