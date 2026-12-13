//! A project's base images on a provider, which each new workspace there starts as a copy of, as
//! `docs/decisions/base-image-is-an-instance.md` says. One is built as the project's first workspace there is made,
//! and another once a workspace made from it finds it old.

mod building;
mod gates;
mod inventory;
mod renewing;
mod settings;

pub(super) use gates::Gates;
pub(super) use renewing::Ages;

#[cfg(test)]
mod inventory_tests;
#[cfg(test)]
mod machine_tests;
#[cfg(test)]
mod tests;
