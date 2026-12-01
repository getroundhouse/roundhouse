//! An area scrolls what it holds until it reaches the end the wheel is turning toward, and then leaves the wheel to the
//! transcript, so a long block can be read into the rest of the chat in one motion.
//!
//! GPUI's own `overflow_y_scroll` never gets the wheel here, and the kit's areas keep it even at their ends. The
//! transcript's list takes each wheel event in the capture phase, so this area acts in the capture phase too, after
//! what it holds, and stops the event only when it moved, or when it keeps its own fling from the transcript.

mod wheel;

pub(crate) use wheel::hears_the_wheel;

mod scrolling;
pub(crate) use scrolling::{ScrollArea, holding_wide};
