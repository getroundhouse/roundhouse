mod controls;
mod download;
mod update_card;
mod update_details;

pub(crate) use controls::CHANGELOG;
use update_card::update_card;

mod version;

pub(super) use version::footer;
