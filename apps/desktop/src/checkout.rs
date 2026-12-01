//! The checkout a build came from, and its note, so several builds open at once, each from its own checkout, can be
//! told apart. Only an unstamped build has one, since a stamped one is the app someone uses rather than one being
//! tried.

use std::path::{Path, PathBuf};

use protocol::Build;

/// `--note TEXT` or `--note=TEXT`.
pub const NOTE_FLAG: &str = "--note";

/// A binary keeps this in a const, given its own `env!("CARGO_MANIFEST_DIR")`, so a stamped build holds no path.
pub const fn built_from(build: Build, manifest_dir: &'static str) -> Option<&'static str> {
    match build.stamped() {
        None => Some(manifest_dir),
        Some(_) => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkout {
    root: PathBuf,
    /// Never empty.
    note: Option<String>,
}

impl Checkout {
    /// A note that says nothing is none.
    pub fn new(root: PathBuf, note: Option<String>) -> Self {
        let note = note.map(|note| note.trim().to_string()).filter(|note| !note.is_empty());
        Self { root, note }
    }

    /// `None` for a stamped build.
    pub fn of_this_build(built_from: Option<&str>, note: Option<String>) -> Option<Self> {
        // The package is `apps/desktop`, two below the top.
        let manifest = Path::new(built_from?);
        Some(Self::new(manifest.ancestors().nth(2).unwrap_or(manifest).to_path_buf(), note))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// For a checkout in a workspace, it's the workspace's name.
    pub fn name(&self) -> String {
        self.root.file_name().map_or_else(|| self.root.display().to_string(), |name| name.to_string_lossy().into())
    }

    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// macOS shows it where the window itself can't be seen, as in the Dock's menu, where every build from a checkout
    /// has the same icon.
    pub fn window_title(&self) -> String {
        match &self.note {
            Some(note) => format!("{} — {note}", self.name()),
            None => self.name(),
        }
    }
}

/// The rest stays in order. The last one given wins.
pub fn take_note(args: &mut Vec<String>) -> Option<String> {
    let mut note = None;
    let mut given = std::mem::take(args).into_iter();
    while let Some(arg) = given.next() {
        if arg == NOTE_FLAG {
            note = given.next();
        } else if let Some(text) = arg.strip_prefix(NOTE_FLAG).and_then(|rest| rest.strip_prefix('=')) {
            note = Some(text.to_string());
        } else {
            args.push(arg);
        }
    }
    note
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(given: &[&str]) -> Vec<String> {
        given.iter().map(ToString::to_string).collect()
    }

    /// Arguments given, the note taken out of them, and what's left.
    type Given = (&'static str, &'static [&'static str], Option<&'static str>, &'static [&'static str]);

    const NOTES: &[Given] = &[
        (
            "as a flag and its value",
            &["aspen", "--note", "Check the diff", "diff"],
            Some("Check the diff"),
            &["aspen", "diff"],
        ),
        ("as one argument", &["--note=Check the diff", "aspen"], Some("Check the diff"), &["aspen"]),
        (
            "the last wins, and other flags stay",
            &["--note", "first", "--notes", "--note=second"],
            Some("second"),
            &["--notes"],
        ),
        ("a flag with nothing after it", &["aspen", "--note"], None, &["aspen"]),
    ];

    #[test]
    fn the_last_note_is_taken_out_of_the_arguments_however_it_is_given() {
        for &(name, given, note, left) in NOTES {
            let mut given = args(given);

            assert_eq!(take_note(&mut given).as_deref(), note, "{name}");
            assert_eq!(given, args(left), "{name}");
        }
    }

    #[test]
    fn a_note_that_says_nothing_is_none() {
        assert_eq!(Checkout::new("/w/aspen".into(), Some("  ".to_string())).note(), None);
        assert_eq!(Checkout::new("/w/aspen".into(), Some(" Check it\n".to_string())).note(), Some("Check it"));
    }

    #[test]
    fn the_title_names_the_checkout_and_says_why_it_is_open() {
        assert_eq!(Checkout::new("/w/aspen".into(), None).window_title(), "aspen");
        let noted = Checkout::new("/w/aspen".into(), Some("Check the diff".to_string()));
        assert_eq!(noted.window_title(), "aspen — Check the diff");
    }

    #[test]
    fn only_an_unstamped_build_is_from_a_checkout_the_one_this_package_is_in() {
        let here = env!("CARGO_MANIFEST_DIR");
        let stamped = protocol::StampedBuild::new("abc123", 1).unwrap().into();

        let checkout = Checkout::of_this_build(built_from(Build::UNSTAMPED, here), None);

        assert_eq!(checkout.unwrap().root().join("apps/desktop"), Path::new(here));
        assert_eq!(Checkout::of_this_build(built_from(stamped, here), None), None);
    }
}
