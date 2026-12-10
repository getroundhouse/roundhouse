mod edge;

pub use edge::ScrollingOn;

mod transitions;
#[cfg(any(test, feature = "testing"))]
pub use transitions::{ALL, along, written};
pub use transitions::{
    CLOSES, DIALOG_CLOSES, DIALOG_OPENS, FADE, OPENS, PANEL, REST, SCROLL, Scrolling, Sliding, WORKING, fade,
};

#[cfg(test)]
mod tests;
