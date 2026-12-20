//! Read again only when the summary gives the file another version, base, status or old path, or its read failed.
//! What was read of it last shows until the next read is taken.

mod file;
mod pages;
mod reading;

pub(super) use file::OneFile;
