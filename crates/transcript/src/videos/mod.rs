//! Each is read from the hub a part at a time, as `video::Parts` asks, and decoded by `video::Player` on a thread of
//! its own, the same on every platform.

mod playing;
mod source;
mod still;

pub use playing::VideoPlayer;
pub(crate) use playing::expand;
pub use source::VideoSource;
pub use still::{Still, still};
