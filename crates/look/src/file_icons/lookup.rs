use gpui_kit::component::Icon;
use gpui_kit::{AnyElement, App, IntoElement as _, Styled as _, Window, img};

use crate::colors::colors;
use crate::icon_sizes::{IconSize, IconSizing as _};

include!(concat!(env!("OUT_DIR"), "/file_icons.rs"));

/// Each is embedded at this size, as `build/file_icons.rs` has it, which a test holds to it.
pub const FILE_ICON: IconSize = IconSize::Large;

pub fn file_icon_asset(path: &str) -> Option<&'static [u8]> {
    find(ICONS, path.strip_prefix("file-icons/")?.strip_suffix(".svg")?)
}

pub fn file_icon(path: &str, window: &Window, cx: &App) -> AnyElement {
    file_icon_at(path, FILE_ICON, window, cx)
}

pub(crate) fn file_icon_at(path: &str, size: IconSize, window: &Window, cx: &App) -> AnyElement {
    match file_kind(path) {
        FILE => plain(FILE, window, cx).sized(size, window).into_any_element(),
        kind => img(asset(kind)).size(size.size(window)).flex_none().into_any_element(),
    }
}

pub fn folder_icon(open: bool, window: &Window, cx: &App) -> Icon {
    plain(if open { OPEN_FOLDER } else { FOLDER }, window, cx)
}

/// An icon in the muted text colour, so it gives way to those that say what a file is.
fn plain(name: &str, window: &Window, cx: &App) -> Icon {
    Icon::empty().path(asset(name)).sized(FILE_ICON, window).flex_none().text_color(colors(cx).text_muted)
}

pub(super) fn asset(name: &str) -> String {
    format!("file-icons/{name}.svg")
}

/// By its name, then by its longest extension, then by the few patterns editors know a kind of file by.
pub(super) fn file_kind(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    find(FILE_NAMES, &name)
        .or_else(|| extensions(&name).find_map(|extension| find(FILE_EXTENSIONS, extension)))
        .or_else(|| by_pattern(&name))
        .unwrap_or(FILE)
}

fn by_pattern(name: &str) -> Option<&'static str> {
    for plain in ["dockerfile", "containerfile"] {
        if name.strip_prefix(plain).is_some_and(|rest| rest.starts_with('.')) {
            return find(FILE_NAMES, plain);
        }
    }
    let rotated = name.rsplit_once('.').is_some_and(|(rest, last)| {
        last.chars().count() == 1 && rest.rsplit_once('.').is_some_and(|(_, extension)| extension == "log")
    });
    rotated.then(|| find(FILE_EXTENSIONS, "log")).flatten()
}

/// Longest first. A leading dot starts one too, so `.env` has `env`.
fn extensions(name: &str) -> impl Iterator<Item = &str> {
    name.match_indices('.').map(move |(at, _)| &name[at + 1..])
}

/// `table` is sorted by name.
fn find<T: Copy>(table: &[(&str, T)], name: &str) -> Option<T> {
    table.binary_search_by_key(&name, |(each, _)| *each).ok().map(|at| table[at].1)
}
