use crate::{Chip, ChipKind, ChipSize, chip};

pub fn removable_file(name: &'static str) -> Chip {
    chip(ChipKind::File, ChipSize::Regular, name).on_remove("remove", |_, _, _| {})
}
