//! Refresh the packages pinned by one adapter. Run from the repository root.

mod download;
mod publishers;
mod run;

fn main() -> anyhow::Result<()> {
    run::refresh(std::env::args().skip(1))
}
