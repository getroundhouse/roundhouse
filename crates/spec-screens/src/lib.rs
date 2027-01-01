//! Gallery screens for both apps, and what their chats say, so a chat reads the same in every client's pictures.

#![expect(clippy::unwrap_used, reason = "gallery checks must fail loudly when they can't read or write a picture")]

pub mod chats;
pub mod directed_chats;
pub mod follow_chats;
pub mod goal_chats;
pub mod long_chats;
pub mod mcp_output;
pub mod model_chats;
pub mod proposal_chats;
pub mod question_chats;
pub mod repeated_calls;
mod settle;
pub mod subagent_chats;

use std::path::{Path, PathBuf};

pub use headless::Picture;
use image::RgbaImage;
pub use settle::{Screenshot, settle};

/// Set to accept how every screen looks now, as its approved image.
pub const UPDATE: &str = "ROUNDHOUSE_UPDATE_SCREENS";

pub struct Screens {
    /// Inside `docs/spec/screens/`, or `None` for that folder itself.
    folder: Option<&'static str>,
}

pub const DESKTOP: Screens = Screens { folder: None };
pub const PHONE: Screens = Screens { folder: Some("phone") };
/// What a ready board frames, by its board's name, what it's drawn for and its ID, such as
/// `components/chip-kinds/desk.pointer.wide/file.regular.desk.chip`.
pub const BOARDS: Screens = Screens { folder: Some("boards") };

pub enum Verdict {
    Matches,
    Differs,
    Missing,
}

impl Screens {
    /// What's wrong with a picture. With [`UPDATE`] set, it's accepted instead of compared. Either way it's kept to
    /// look at.
    pub fn look_at(&self, name: &str, picture: &Picture) -> Vec<String> {
        let mut problems = Vec::new();
        // A picture that never stops changing can't look the same from one run to the next, so it can't be compared.
        if !picture.settled {
            self.keep_to_look_at(name, picture);
            problems.push(format!("{name} keeps changing"));
        } else if std::env::var_os(UPDATE).is_some() {
            self.accept(name, &picture.image);
            self.copy_to_look_at(name);
        } else {
            match self.compare(name, &picture.image) {
                // The approved PNG already encodes these exact pixels, so copying avoids re-encoding it.
                Verdict::Matches => self.copy_to_look_at(name),
                Verdict::Differs => {
                    self.keep_to_look_at(name, picture);
                    problems.push(format!("{name} no longer matches its image"));
                }
                Verdict::Missing => {
                    self.keep_to_look_at(name, picture);
                    problems.push(format!("{name} has no image"));
                }
            }
        }
        problems
    }

    pub fn keep_to_look_at(&self, name: &str, picture: &Picture) {
        picture.image.save(self.to_look_at(name)).unwrap();
    }

    fn copy_to_look_at(&self, name: &str) {
        std::fs::copy(self.path(name), self.to_look_at(name)).unwrap();
    }

    /// Where a picture is kept to look at, in a folder that's there, since a name can hold folders.
    fn to_look_at(&self, name: &str) -> PathBuf {
        let file = self.within(&root().join(".context/gallery")).join(format!("{name}.png"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        file
    }

    pub fn compare(&self, name: &str, drawn: &RgbaImage) -> Verdict {
        compare_file(&self.path(name), drawn)
    }

    pub fn accept(&self, name: &str, drawn: &RgbaImage) {
        accept_file(&self.path(name), drawn);
    }

    pub fn without_a_screen(&self, screens: &[&str]) -> Vec<String> {
        let images = std::fs::read_dir(self.dir()).into_iter().flatten().map(|entry| entry.unwrap().path());
        images
            .filter(|path| path.extension().is_some_and(|e| e == "png"))
            .filter_map(|path| path.file_stem().map(|stem| stem.to_string_lossy().into_owned()))
            .filter(|stem| !screens.contains(&stem.as_str()))
            .collect()
    }

    /// Unused pictures under `folder`, or anywhere in the gallery for `""`. Names always include the folder,
    /// such as `components/chip-kinds/desk.pointer.wide/file.regular.desk.chip`.
    pub fn without_a_name(&self, folder: &str, named: &[String]) -> Vec<String> {
        unused_in(&self.dir(), folder, named)
    }

    /// A file kept beside the screens' images, by `name` with its extension.
    pub fn beside(&self, name: &str) -> PathBuf {
        self.dir().join(name)
    }

    fn dir(&self) -> PathBuf {
        self.within(&root().join("docs/spec/screens"))
    }

    fn within(&self, dir: &Path) -> PathBuf {
        self.folder.map_or_else(|| dir.to_path_buf(), |folder| dir.join(folder))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir().join(format!("{name}.png"))
    }
}

fn unused_in(root: &Path, folder: &str, named: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
    images_in(&root.join(folder), &prefix, &mut found);
    found.retain(|name| !named.contains(name));
    found
}

/// Each PNG in `dir` and the folders in it, by its path from the gallery root without `.png`.
fn images_in(dir: &Path, prefix: &str, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            let folder = path.file_name().unwrap().to_string_lossy().into_owned();
            images_in(&path, &format!("{prefix}{folder}/"), found);
        } else if path.extension().is_some_and(|extension| extension == "png") {
            let stem = path.file_stem().unwrap().to_string_lossy();
            found.push(format!("{prefix}{stem}"));
        }
    }
}

/// Exact, because the same screen draws the same pixels every time on one machine, so any difference is a change.
pub fn compare_file(path: &Path, drawn: &RgbaImage) -> Verdict {
    if !path.exists() {
        return Verdict::Missing;
    }
    let bytes = std::fs::read(path).unwrap();
    assert!(
        !bytes.starts_with(LFS_POINTER.as_bytes()),
        "{} is Git LFS's pointer to the image, not the image, since this checkout hasn't fetched it. Install git-lfs, \
         then run `git lfs install` and `git lfs pull`",
        path.display()
    );
    if image::load_from_memory(&bytes).unwrap().into_rgba8() == *drawn { Verdict::Matches } else { Verdict::Differs }
}

const LFS_POINTER: &str = "version https://git-lfs.github.com/spec/v1";

pub fn accept_file(path: &Path, drawn: &RgbaImage) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    drawn.save(path).unwrap();
}

pub fn report(problems: &[String]) {
    assert!(
        problems.is_empty(),
        "{}\n\nWhat each screen looks like now is in .context/gallery/. If a change is meant, {UPDATE}=1 accepts it.",
        problems.join("\n")
    );
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_checks_only_its_folder_but_the_full_gallery_catches_removed_boards_too() {
        let root = tempfile::tempdir().unwrap();
        let current = "components/cards/desk/form";
        let stale = "components/cards/desk/removed";
        let other = "components/cards-small/desk/form";
        for name in [current, stale, other] {
            let file = root.path().join(format!("{name}.png"));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, []).unwrap();
        }

        let named = [current.to_owned()];
        assert_eq!(unused_in(root.path(), "components/cards", &named), [stale]);
        let mut all = unused_in(root.path(), "", &named);
        all.sort();
        assert_eq!(all, [other, stale]);
    }

    #[test]
    #[should_panic(expected = "is Git LFS's pointer to the image")]
    fn an_image_not_fetched_from_lfs_says_how_to_fetch_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("home.png");
        let pointer = format!("{LFS_POINTER}\noid sha256:{}\nsize 182421\n", "0".repeat(64));
        std::fs::write(&path, pointer).unwrap();
        compare_file(&path, &RgbaImage::new(1, 1));
    }
}
