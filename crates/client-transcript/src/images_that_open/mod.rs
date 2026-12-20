//! An image in a chat or on a proposal's page is drawn to fit its column, and a click opens it over the window in the
//! view an image zooms and moves in wherever it's opened.

mod drawable;
mod inline;
mod opened;
mod room;

pub(crate) use drawable::{Decoded, Drawable, Picture};
pub(crate) use inline::{drawn, opening, whole};
pub(crate) use room::{fitted, room};
