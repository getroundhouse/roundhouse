//! An image in a chat or on a proposal's page is drawn to fit its column, and a click opens it over the window in the
//! view an image zooms and moves in wherever it's opened.

mod held;
mod inline;
mod opened;
mod room;

pub(crate) use held::{Decoded, Held};
pub(crate) use inline::{opening, picture, whole};
pub(crate) use room::{fitted, room};
