//! A board: a design as a tree of its parts, drawn by the app's own engine. Its parts are a title and status,
//! sections, a rail of what's to decide and what's decided, notes pinned to an element by its ID, and open questions
//! with their options side by side. What's in them is the real components, a foundation's values as [`values`] draws
//! them from `look`, app scenes, and what lays out and explains the board,
//! which is boxes, text and shapes in `look`'s tokens. A board is written in Rust, as [`outline`] has it, and the
//! `boards` program, in `design/boards`, holds the repo's boards and is [`run`].

#![warn(clippy::wildcard_enum_match_arm)]

// GPUI's macros write their paths from `::gpui`, which is the kit until #3562.
extern crate gpui_kit as gpui;

#[cfg(target_os = "macos")]
mod gallery;
mod id;
mod listed;
mod model;
mod nearest;
pub mod outline;
pub mod prelude;
mod program;
mod refusal;
mod render;
pub mod values;
mod view;

#[cfg(target_os = "macos")]
pub use gallery::Gallery;
pub use id::{BadId, Id};
pub use listed::Listed;
pub use model::DrawnAt;
pub use program::run;
pub use refusal::{Place, Problem, Refusal};
pub use render::{
    Changed, Framed, READ_WHOLE, RenderError, Rendered, Warning, changed, compare, frames, look, outlined, overview,
    render, render_in_pieces,
};
