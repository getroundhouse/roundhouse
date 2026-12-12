//! A project's base images on a provider, which each new workspace there starts as a copy of, as
//! `docs/decisions/base-image-is-an-instance.md` says.

mod building;
mod gates;

pub(super) use gates::Gates;

#[cfg(test)]
mod tests;
