//! Rules from the standards and principles in `docs/`, checked against the real dependency graph, source tree and docs,
//! so breaking one fails the build rather than waiting to be noticed in review.

#![cfg(test)]

mod dependencies;
mod design;
mod design_paths;
mod design_system;
mod docs;
mod environments;
mod icons;
mod licenses;
mod logs;
mod phrases;
mod rules_have_tests;
mod rust_standards;
mod screens_in_lfs;
mod sentences;
mod ui_tests;
mod unconfirmed_rules;
mod waits;
mod workspace;
