//! The hub's headless Chrome, as `docs/decisions/hub-runs-its-own-browser.md` says.

#![warn(clippy::wildcard_enum_match_arm)]

mod builds;
mod client;
mod contexts;
mod launch;
mod listing;
mod openable;
mod pages;
mod platform;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod unpacking;
mod version;

pub use builds::{Build, Builds, Source, UpdateError, Updated};
pub use client::{Client, CommandError, Event, Events, SessionId};
pub use contexts::{
    ContextId, Contexts, Dialog, DialogKind, ElementNumber, Named, Screenshot, Showing, TABS_AT_ONCE, Tab, TabError,
    TabEvents, TargetId, Unnumbered,
};
pub use launch::{Browser, LaunchError, StartError};
pub use listing::{GOOGLES_LISTING, ListingError, Offered};
pub use openable::{NotOpened, Openable};
pub use pages::{
    ActError, Acted, AfterAction, Challenge, Direction, Element, ElementError, Evaluated, Filled, Found, HistoryEntry,
    Key, Load, NotActed, Reading, Refusal, Scrolled, TextField, Typed, UnknownKey,
};
pub use platform::Platform;
pub use unpacking::UnpackError;
pub use version::{NotAVersion, Version};
