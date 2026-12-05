//! What each screen looks like now goes in `.context/gallery/phone/`, for looking at.

#![cfg(test)]

mod approved;
mod capture;
mod components;
mod every_screen;
mod screens;
mod voice_screens;
mod worlds;

pub(crate) use every_screen::every_screen;
