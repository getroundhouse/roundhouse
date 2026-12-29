//! Every tooltip is the kit's, built by the kit's own parts as well as by `look`'s, so `look` sets how every one is
//! drawn, once, with [`style`].

#[cfg(test)]
mod tests;

mod style;
mod tooltip;
pub(crate) use style::style;
pub(crate) use tooltip::shown_above;
#[cfg(any(test, feature = "testing"))]
pub use tooltip::shown_tooltip;
pub use tooltip::{Tooltipped, shown_beside, tooltip_words};
