use std::path::Path;

use anyhow::{Context as _, Result, bail};

use crate::{Area, Index, Places, Size, area};

/// Every area the spec's README lists, in its order, each with the parts its file lists, and theirs. A file nothing
/// lists is refused, so whatever reads the spec with this reads all of it.
pub fn read(spec: &Path) -> Result<Index> {
    let readme = spec.join("README.md");
    let readme = std::fs::read_to_string(&readme).with_context(|| format!("reading {}", readme.display()))?;
    let areas = listed(&readme).into_iter().map(|(file, covers)| with_its_parts(spec, &file, &covers));
    let mut index = Index { areas: areas.collect::<Result<_>>()? };
    for screen in index.blocks_mut().flat_map(|block| &mut block.screens) {
        let image = spec.join(&screen.image);
        screen.size = png_size(&image);
        screen.places = places(&image.with_extension("json"))?;
    }
    let mut unlisted = Vec::new();
    markdown_in(spec, "", &mut unlisted)?;
    unlisted.retain(|file| file != "README.md" && index.files().all(|listed| listed.file != *file));
    if !unlisted.is_empty() {
        bail!(
            "nothing lists these files of docs/spec/: {unlisted:?}. The README lists each area's file, and a file \
             lists the files of its parts, which are in the folder named for it"
        );
    }
    Ok(index)
}

/// The file at `file`, from `docs/spec/`, with each part it lists, and theirs. Its parts are the files it lists that are
/// in the folder named for it, as `chats/tool-calls.md` is a part of `chats.md`, so a file has one place to be listed.
fn with_its_parts(spec: &Path, file: &str, covers: &str) -> Result<Area> {
    let path = spec.join(file);
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let mut read = area(file, covers, &text)?;
    let folder = format!("{}/", file.trim_end_matches(".md"));
    let in_its_folder = |part: &str| part.strip_prefix(&folder).is_some_and(|name| !name.contains('/'));
    for (part, covers) in listed(&text).into_iter().filter(|(part, _)| in_its_folder(part)) {
        read.parts.push(with_its_parts(spec, &part, &covers)?);
    }
    Ok(read)
}

/// Each Markdown file under `folder` of the spec, by its path from `docs/spec/`.
fn markdown_in(spec: &Path, folder: &str, files: &mut Vec<String>) -> Result<()> {
    let path = spec.join(folder);
    for entry in std::fs::read_dir(&path).with_context(|| format!("reading {}", path.display()))? {
        let entry = entry?;
        let name = format!("{folder}{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            markdown_in(spec, &format!("{name}/"), files)?;
        } else if Path::new(&name).extension().is_some_and(|extension| extension == "md") {
            files.push(name);
        }
    }
    Ok(())
}

/// Empty if the gallery keeps nothing at `path`, as for any screen but a sheet.
fn places(path: &Path) -> Result<Places> {
    let read = || format!("reading {}", path.display());
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).with_context(read),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Places::new()),
        Err(error) => Err(error).with_context(read),
    }
}

pub(crate) fn png_size(path: &Path) -> Option<Size> {
    let mut header = [0; 24];
    std::io::Read::read_exact(&mut std::fs::File::open(path).ok()?, &mut header).ok()?;
    let png = header.starts_with(b"\x89PNG\r\n\x1a\n") && &header[12..16] == b"IHDR";
    let number = |at: usize| header[at..at + 4].try_into().ok().map(u32::from_be_bytes);
    png.then(|| Some(Size { width: number(16)?, height: number(20)? })).flatten()
}

/// Each Markdown file `list` lists, with what it covers, read from rows such as `| `chats.md` | Chats |`. The README
/// lists the areas' files so, and a file its parts'.
pub(crate) fn listed(list: &str) -> Vec<(String, String)> {
    let row = |line: &str| {
        let (file, covers) = line.strip_prefix("| `")?.split_once("` | ")?;
        let covers = covers.strip_suffix(" |")?;
        let markdown = Path::new(file).extension().is_some_and(|extension| extension == "md");
        markdown.then(|| (file.to_string(), covers.to_string()))
    };
    list.lines().filter_map(row).collect()
}
