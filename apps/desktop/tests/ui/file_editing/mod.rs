//! Typing in a file's lines in the file tab, and saving what's typed. They open on the in-memory hub `all_files`
//! browses, which saves as the worker does, but for the one that changes a file on disk.

#![cfg(test)]

mod blocked;
mod changed;
mod editing;
mod leaving;
mod quitting;
mod read_again;
mod saving;
