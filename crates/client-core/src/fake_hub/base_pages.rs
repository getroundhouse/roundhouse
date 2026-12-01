use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FileContents, FileOpened, FilePage, FilePages, OpenedText, PageLine};

use super::world::World;

/// As the worker pages them.
const PAGE_LINES: u32 = 256;

/// As `worker::files::contents::MAX_TEXT_BYTES`.
const MAX_TEXT_BYTES: u64 = 4 * 1024 * 1024;

pub(super) fn opened(world: &World, path: &str) -> Result<FileOpened, ApiError> {
    let text = base_text(world, path)?;
    let lines = u32::try_from(text.lines().count()).unwrap();
    let bytes = u64::try_from(text.len()).unwrap();
    let pages = if bytes <= MAX_TEXT_BYTES {
        pages_of(text, PAGE_LINES, &(0..lines.div_ceil(PAGE_LINES)).collect::<Vec<_>>())
    } else {
        Vec::new()
    };
    Ok(FileOpened::Text(OpenedText { bytes, lines, page_lines: PAGE_LINES, pages }))
}

pub(super) fn paged(world: &World, path: &str, page_lines: u32, pages: &[u32]) -> Result<FilePages, ApiError> {
    Ok(FilePages { pages: pages_of(base_text(world, path)?, page_lines, pages) })
}

fn base_text<'a>(world: &'a World, path: &str) -> Result<&'a str, ApiError> {
    match world.base_files.get(path) {
        Some(FileContents::Text { text }) => Ok(text),
        _ => Err(ApiError::new(ErrorCode::NotFound, "no text in the base")),
    }
}

fn pages_of(text: &str, page_lines: u32, pages: &[u32]) -> Vec<FilePage> {
    let (lines, size): (Vec<&str>, usize) = (text.lines().collect(), usize::try_from(page_lines).unwrap());
    let page = |index: u32| {
        let first = usize::try_from(index).unwrap() * size;
        let lines = lines.get(first..(first + size).min(lines.len()))?;
        let lines = lines.iter().map(|line| PageLine { text: (*line).to_string(), cut: None }).collect();
        Some(FilePage { index, lines })
    };
    pages.iter().filter_map(|index| page(*index)).collect()
}
