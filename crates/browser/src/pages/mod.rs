//! What the hub's tools do in a tab's page: opening an address and going back, reading the page and its elements,
//! running a script in it, clicking, typing, pressing keys, scrolling and answering a dialog. Each waits no longer than
//! the time it's given, and none waits behind a dialog.

mod acting;
mod arriving;
mod dialogs;
mod elements;
mod evaluating;
mod forms;
mod going;
mod keys;
mod pointing;
mod reading;
mod scrolling;
mod settling;

pub use acting::{ActError, NotActed, TextField, Typed};
pub use arriving::{Acted, AfterAction, Challenge, Load, Refusal};
pub use elements::{Element, ElementError, Found};
pub use evaluating::Evaluated;
pub use forms::Filled;
pub use going::HistoryEntry;
pub use keys::{Key, UnknownKey};
pub use reading::Reading;
pub use scrolling::{Direction, Scrolled};
