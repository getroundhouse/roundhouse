//! Holds the design system in `design/Styles/default.ds` to the app's values of the same names, both ways: the
//! foundations' here, and a component's own in its module's tests, through `of_component`.

mod components;
mod reading;
mod tests;

pub(crate) use components::of_component;
