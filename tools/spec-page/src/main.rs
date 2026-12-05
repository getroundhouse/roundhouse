//! Draws the spec as a page to open in a browser, in `.context/spec/`.

mod design;
mod page;

use std::path::Path;

use anyhow::Result;

fn main() -> Result<()> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let spec = repo.join("docs/spec");
    let mut index = spec_index::read(&spec)?;
    index.link(spec_index::linked_tests(&repo)?)?;
    index.link_pictures(spec_index::linked_pictures(&repo)?)?;
    let out = repo.join(".context/spec");
    let page = page::write(&index, &spec, &out)?;
    let design = design::write(&index, &out)?;
    println!("{}\n{}", page.display(), design.display());
    Ok(())
}
