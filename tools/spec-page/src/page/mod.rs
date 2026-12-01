//! The page's folder is as deep in the repo as `docs/spec/`, and the spec's screens are copied into it, so what the
//! spec points to, such as `screens/chat.png` or the app's icon in `../../apps/`, is found from the page.

#[cfg(test)]
mod tests;

mod html;

#[cfg(test)]
pub(crate) use html::draw;
pub(crate) use html::{marked, write};
