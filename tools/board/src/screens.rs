use std::path::{Path, PathBuf};

/// The gallery's approved images of the app's screens, which a board shows by name, so how a part is now is never
/// drawn by hand. They're the PNGs in a folder, `docs/spec/screens` in the repo, and in the folders in it, such as
/// `phone` for the iPhone's.
#[derive(Clone, Debug)]
pub struct Screens {
    folder: PathBuf,
}

/// Why a screen's image has no size to give.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// The checkout holds Git LFS's pointer to the image, not the image.
    NotFetched,
    Unreadable(String),
}

/// What a file Git LFS hasn't fetched starts with.
const LFS_POINTER: &[u8] = b"version https://git-lfs.github.com/spec/v1";

impl Screens {
    pub fn in_folder(folder: impl Into<PathBuf>) -> Self {
        Screens { folder: folder.into() }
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

    pub(crate) fn file(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.png"))
    }

    /// How big the screen's image is, in pixels, read from its first bytes.
    pub(crate) fn pixels(&self, name: &str) -> Result<(u32, u32), Unread> {
        let file = self.file(name);
        image::image_dimensions(&file).map_err(|error| {
            if std::fs::read(&file).is_ok_and(|bytes| bytes.starts_with(LFS_POINTER)) {
                Unread::NotFetched
            } else {
                Unread::Unreadable(error.to_string())
            }
        })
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
        assert_eq!(screens.pixels("home"), Ok((6, 4)));
        assert_eq!(screens.pixels("phone/chat"), Ok((2, 8)));
        assert_eq!(screens.pixels("about"), Err(Unread::NotFetched));
        assert!(matches!(screens.pixels("torn"), Err(Unread::Unreadable(_))));
        assert_eq!(Screens::in_folder(folder.path().join("gone")).names(), [] as [String; 0]);
    }
}
