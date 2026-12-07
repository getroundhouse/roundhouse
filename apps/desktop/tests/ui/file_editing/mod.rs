//! Typing in a file's lines in the file tab, and saving what's typed. They open on the fake hub `all_files` browses,
//! which saves as the worker does, but for the one that changes a file on disk.

#![cfg(test)]

mod blocked;
mod editing;
mod leaving;
mod read_again;
mod saving;
