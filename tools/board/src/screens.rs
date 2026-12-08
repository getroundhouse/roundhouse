use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::model::Drawn;

/// The gallery's images of the app's screens, which a board shows by name, so how a part is now is never drawn by
/// hand. The approved ones are the PNGs in a folder, `docs/spec/screens` in the repo, and in the folders in it, such
/// as `phone` for the iPhone's. A screen's whole window, and a screen from a build with a change, are in the folder
/// the gallery draws into when it's asked, `.context/gallery` in the repo, which no checkout has until then.
#[derive(Clone, Debug)]
pub struct Screens {
    folder: PathBuf,
    drawn: Option<PathBuf>,
}

/// Why a screen's image has no size to give.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// The checkout holds Git LFS's pointer to the image, not the image.
    NotFetched,
    /// The gallery hasn't drawn it: a window, or a screen from a build.
    NotDrawn,
    Unreadable(String),
}

/// What a file Git LFS hasn't fetched starts with.
const LFS_POINTER: &[u8] = b"version https://git-lfs.github.com/spec/v1";

impl Screens {
    pub fn in_folder(folder: impl Into<PathBuf>) -> Self {
        Screens { folder: folder.into(), drawn: None }
    }

    /// With `folder` as where the gallery draws a screen's window, and a screen from a build, when it's asked to.
    #[must_use]
    pub fn drawn_in(mut self, folder: impl Into<PathBuf>) -> Self {
        self.drawn = Some(folder.into());
        self
    }

    /// Each screen's name, in order: its image's file without `.png`, after its folder for one in a folder, as
    /// `phone/chat`. Only the files' names are read, so a checkout that holds Git LFS's pointers has them all. A folder
    /// that can't be read has none.
    pub(crate) fn names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for path in entries(&self.folder) {
            if path.is_dir() {
                let folder = path.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
                names.extend(entries(&path).iter().filter_map(|file| Some(format!("{folder}/{}", image(file)?))));
            } else {
                names.extend(image(&path));
            }
        }
        names.sort();
        names
    }

    /// Where the picture of the screen that `drawn` says is: the approved one, or one the gallery draws when asked,
    /// which is in `windows` for a window, inside `built/<name>` for a build.
    pub(crate) fn file(&self, name: &str, drawn: &Drawn) -> PathBuf {
        if drawn.approved() {
            return self.folder.join(format!("{name}.png"));
        }
        // With nowhere the gallery draws, it's a file that's never there, so the picture is one that isn't drawn.
        let mut folder = self.drawn.clone().unwrap_or_else(|| self.folder.join("not drawn"));
        if let Some(built) = &drawn.built {
            folder = folder.join("built").join(built.as_str());
        }
        if drawn.window {
            folder = folder.join("windows");
        }
        folder.join(format!("{name}.png"))
    }

    /// How big the screen's image is, in pixels, read from its first bytes.
    pub(crate) fn pixels(&self, name: &str, drawn: &Drawn) -> Result<(u32, u32), Unread> {
        let file = self.file(name, drawn);
        if !drawn.approved() && !file.exists() {
            return Err(Unread::NotDrawn);
        }
        image::image_dimensions(&file).map_err(|error| {
            if std::fs::read(&file).is_ok_and(|bytes| bytes.starts_with(LFS_POINTER)) {
                Unread::NotFetched
            } else {
                Unread::Unreadable(error.to_string())
            }
        })
    }

    /// How long ago the gallery drew the picture, for one it draws when asked, which is the checkout as it was then.
    pub(crate) fn age(&self, name: &str, drawn: &Drawn) -> Option<Duration> {
        if drawn.approved() {
            return None;
        }
        std::fs::metadata(self.file(name, drawn)).ok()?.modified().ok()?.elapsed().ok()
    }
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect()
}

/// The file's name without `.png`, if it's a PNG.
fn image(file: &Path) -> Option<String> {
    let png = file.extension().is_some_and(|extension| extension == "png");
    (png && file.is_file()).then(|| file.file_stem()).flatten().map(|stem| stem.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use image::RgbaImage;

    use super::*;

    #[test]
    fn a_screen_is_named_by_its_file_and_sized_only_once_its_image_is_fetched() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("phone")).unwrap();
        RgbaImage::new(6, 4).save(folder.path().join("home.png")).unwrap();
        RgbaImage::new(2, 8).save(folder.path().join("phone/chat.png")).unwrap();
        let pointer = format!("version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 1\n", "0".repeat(64));
        std::fs::write(folder.path().join("about.png"), pointer).unwrap();
        std::fs::write(folder.path().join("torn.png"), "not a picture").unwrap();
        std::fs::write(folder.path().join("notes.md"), "").unwrap();
        let screens = Screens::in_folder(folder.path());

        assert_eq!(screens.names(), ["about", "home", "phone/chat", "torn"]);
        let approved = Drawn::default();
        assert_eq!(screens.pixels("home", &approved), Ok((6, 4)));
        assert_eq!(screens.pixels("phone/chat", &approved), Ok((2, 8)));
        assert_eq!(screens.pixels("about", &approved), Err(Unread::NotFetched));
        assert!(matches!(screens.pixels("torn", &approved), Err(Unread::Unreadable(_))));
        assert_eq!(Screens::in_folder(folder.path().join("gone")).names(), [] as [String; 0]);
    }

    #[test]
    fn a_window_and_a_screen_from_a_build_are_where_the_gallery_draws_them_and_unread_until_it_has() {
        let (approved, drawn) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let screens = Screens::in_folder(approved.path()).drawn_in(drawn.path());
        let window = Drawn { window: true, built: None };
        let red = Drawn { window: false, built: Some("red".parse().unwrap()) };
        let red_window = Drawn { window: true, built: red.built.clone() };

        assert_eq!(screens.file("home", &window), drawn.path().join("windows/home.png"));
        assert_eq!(screens.file("home", &red), drawn.path().join("built/red/home.png"));
        assert_eq!(screens.file("home", &red_window), drawn.path().join("built/red/windows/home.png"));
        assert_eq!(screens.pixels("home", &window), Err(Unread::NotDrawn));
        assert_eq!(screens.age("home", &window), None, "nothing is drawn yet");

        std::fs::create_dir_all(drawn.path().join("windows")).unwrap();
        RgbaImage::new(10, 6).save(drawn.path().join("windows/home.png")).unwrap();

        assert_eq!(screens.pixels("home", &window), Ok((10, 6)));
        assert!(screens.age("home", &window).is_some(), "when it was drawn");
        assert_eq!(screens.age("home", &Drawn::default()), None, "an approved picture has no age to say");
    }
}
