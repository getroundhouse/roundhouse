use gpui_kit::App;

use crate::file_view::{FilePreview, is_drawing};
use crate::patch::FilePatch;
use crate::shared_choice::chosen;

/// A file that isn't text, or an SVG.
pub(crate) fn has_pictures(file: &FilePatch) -> bool {
    file.is_binary() || is_drawing(file.path())
}

/// A file that isn't text, or an SVG while the file tab's Preview is chosen, which shows it compared as images are,
/// where Source shows its lines.
pub(crate) fn shows_pictures(file: &FilePatch, cx: &App) -> bool {
    file.is_binary() || (has_lines_too(file) && chosen::<FilePreview>(cx) == FilePreview::Preview)
}

/// An SVG git diffs as text, which has a Source to show, unlike one it holds as binary, such as one kept in LFS.
pub(crate) fn has_lines_too(file: &FilePatch) -> bool {
    !file.is_binary() && is_drawing(file.path())
}
