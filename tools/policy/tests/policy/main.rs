//! Rules from the standards and principles in `docs/`, checked against the real dependency graph, source tree and docs,
//! so breaking one fails the build rather than waiting to be noticed in review.

#![cfg(test)]

mod board_only;
mod checkout_paths;
mod client_six;
mod dependencies;
mod design_system;
mod docs;
mod environments;
mod icons;
mod licenses;
mod logs;
mod phrases;
mod rust_standards;
mod screens_in_lfs;
mod sentences;
mod shipped_binaries;
mod stand_ins;
mod ui_tests;
mod waits;
mod wall_time;
mod workspace;
