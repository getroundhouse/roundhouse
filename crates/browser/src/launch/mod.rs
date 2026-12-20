//! Starting headless Chrome from the newest build that starts, so a page can't tell it's automated, and stopping it.

mod browser;
mod running;
mod switches;

pub use browser::{Browser, StartError};
pub use running::LaunchError;
