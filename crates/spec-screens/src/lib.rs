//! The spec's screens, for the galleries that draw them, and what their chats say, so a chat reads the same in every
//! client's pictures.

#![expect(clippy::unwrap_used, reason = "only tests use it, so failing loudly is what it should do")]

// The fake hub the chats are made for is on a Unix socket.
#[cfg(unix)]
pub mod chats;
#[cfg(unix)]
pub mod proposal_chats;
#[cfg(unix)]
pub mod question_chats;
#[cfg(unix)]
pub mod subagent_chats;

use std::path::{Path, PathBuf};

pub use headless::Picture;
use image::RgbaImage;
use spec_index::ScreenSpec;

/// Set to accept how every screen looks now, as its approved image.
pub const UPDATE: &str = "ROUNDHOUSE_UPDATE_SCREENS";

pub struct Screens {
    /// Inside `docs/spec/screens/`, or `None` for that folder itself.
    folder: Option<&'static str>,
}

pub const DESKTOP: Screens = Screens { folder: None };
pub const PHONE: Screens = Screens { folder: Some("phone") };

pub enum Verdict {
    Matches,
    Differs,
    Missing,
}

impl Screens {
    /// What's wrong with a picture. With [`UPDATE`] set, it's accepted instead of compared. Either way it's kept to
    /// look at.
    pub fn look_at(&self, name: &str, spec: &str, picture: &Picture) -> Vec<String> {
        let mut problems: Vec<String> = self.misplaced(name, spec).into_iter().collect();
        self.keep_to_look_at(name, picture);
        // A picture that never stops changing can't look the same from one run to the next, so it can't be compared.
        if !picture.settled {
            problems.push(format!("{name} keeps changing"));
        } else if std::env::var_os(UPDATE).is_some() {
            self.accept(name, &picture.image);
        } else {
            match self.compare(name, &picture.image) {
                Verdict::Matches => {}
                Verdict::Differs => problems.push(format!("{name} no longer matches its image")),
                Verdict::Missing => problems.push(format!("{name} has no image")),
            }
        }
        problems
    }

    pub fn keep_to_look_at(&self, name: &str, picture: &Picture) {
        let out = self.within(&root().join(".context/gallery"));
        std::fs::create_dir_all(&out).unwrap();
        picture.image.save(out.join(format!("{name}.png"))).unwrap();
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

    /// What's wrong with where the spec has the screen, if anything. `spec` is a file of `docs/spec/` that shows its
    /// picture, or a rule of a file that doesn't, which the picture is of, and whether the picture is unconfirmed, as
    /// [`ScreenSpec`] says. Nothing here draws,
    /// so it's checked wherever the tests run, though a gallery draws only on the Mac that approved its images.
    pub fn misplaced(&self, name: &str, spec: &str) -> Option<String> {
        let spec = match ScreenSpec::parse(spec) {
            Ok(spec) => spec,
            Err(wrong) => return Some(format!("{name}: {wrong}")),
        };
        let text = std::fs::read_to_string(root().join("docs/spec").join(spec.file)).unwrap_or_default();
        self.misplaced_in(name, &spec, &text)
    }

    fn misplaced_in(&self, name: &str, spec: &ScreenSpec, text: &str) -> Option<String> {
        let file = spec.file;
        let shown = text.contains(&self.shown_as(name, file));
        let Some(rule) = spec.rule else {
            return (!shown).then(|| format!("docs/spec/{file} doesn't show {name}"));
        };
        let folder = self.folder.map_or_else(String::new, |folder| format!("{folder}/"));
        match spec_index::area(file, "", text) {
            Ok(read) => read.misnamed_by(name, &format!("screens/{folder}{name}.png"), rule),
            Err(error) => Some(format!("{name} names a rule of docs/spec/{file}: {error:#}")),
        }
    }

    /// How `spec`, a file of `docs/spec/`, points to the screen's image from its own folder. The file of an area's part
    /// is in the area's folder, such as `chats/tool-calls.md`, so it's a folder below where the screens are.
    fn shown_as(&self, name: &str, spec: &str) -> String {
        let up = "../".repeat(spec.matches('/').count());
        let folder = self.folder.map_or_else(String::new, |folder| format!("{folder}/"));
        format!("]({up}screens/{folder}{name}.png)")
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
    if image::load_from_memory(&bytes).unwrap().to_rgba8() == *drawn { Verdict::Matches } else { Verdict::Differs }
}

const LFS_POINTER: &str = "version https://git-lfs.github.com/spec/v1";

pub fn accept_file(path: &Path, drawn: &RgbaImage) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    drawn.save(path).unwrap();
}

pub fn report(problems: &[String]) {
    assert!(
        problems.is_empty(),
        "{}\n\nWhat each screen looks like now is in .context/gallery/. If a change is meant, {UPDATE}=1 accepts it, \
         and changing a confirmed screen needs the owner's approval, as docs/spec/README.md says.",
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
    fn a_file_points_to_a_screen_from_its_own_folder() {
        assert_eq!(DESKTOP.shown_as("chat", "chats.md"), "](screens/chat.png)");
        assert_eq!(DESKTOP.shown_as("tool-failures", "chats/tool-calls.md"), "](../screens/tool-failures.png)");
        assert_eq!(PHONE.shown_as("chat", "mobile/chat.md"), "](../screens/phone/chat.png)");
        assert_eq!(DESKTOP.shown_as("tool-web", "chats/tool-calls/web-calls.md"), "](../../screens/tool-web.png)");
    }

    #[test]
    fn a_screen_is_shown_by_its_file_or_names_a_rule_of_it_and_never_both() {
        let text = "# Web calls\n\n- **On its line:** the site.\n\n  ![A search](../../screens/tool-web.png)\n";
        let file = "chats/tool-calls/web-calls.md";
        let misplaced = |name: &str, spec: &str| DESKTOP.misplaced_in(name, &ScreenSpec::parse(spec).unwrap(), text);

        assert_eq!(misplaced("tool-web", file), None);
        assert_eq!(misplaced("tool-web", &format!("{file}, unconfirmed")), None);
        assert!(misplaced("tool-fetch", &format!("{file}, unconfirmed")).unwrap().ends_with("doesn't show tool-fetch"));
        assert_eq!(misplaced("tool-fetch", &format!("{file}#on-its-line")), None);
        assert!(misplaced("tool-fetch", file).unwrap().ends_with("web-calls.md doesn't show tool-fetch"));
        assert!(misplaced("tool-fetch", &format!("{file}#opened")).unwrap().contains("has no rule \"opened\""));
        assert!(misplaced("tool-web", &format!("{file}#on-its-line")).unwrap().contains("so drop one"));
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
