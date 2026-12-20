//! Archives and listings as Chrome for Testing publishes them, for tests to serve, and the build of Chrome the real
//! browser's test starts.

use std::io::{self, Cursor, Write as _};
use std::path::Path;

use serde_json::{Value, json};
use zip::ZipWriter;
use zip::result::ZipResult;
use zip::write::SimpleFileOptions;

use crate::{Builds, Platform, Source, Version};

/// A zip archive, written as a test lists its entries.
#[derive(Default)]
pub struct Archive(Vec<Entry>);

enum Entry {
    Dir(String),
    File { name: String, mode: u32, body: Vec<u8> },
    Link { name: String, target: String },
}

impl Archive {
    /// A build for `platform` whose program is `program`, in the folder its archive has, beside another file.
    pub fn build(platform: Platform, program: &[u8]) -> ZipResult<Vec<u8>> {
        let folder = format!("chrome-{}", platform.listed_as());
        let program_name = platform.program().to_string_lossy().replace('\\', "/");
        let archive = Self::default().dir(&format!("{folder}/resources/")).file(&program_name, 0o755, program);
        archive.file(&format!("{folder}/resources/strings.pak"), 0o644, b"strings").bytes()
    }

    #[must_use]
    pub fn dir(mut self, name: &str) -> Self {
        self.0.push(Entry::Dir(name.to_string()));
        self
    }

    #[must_use]
    pub fn file(mut self, name: &str, mode: u32, body: &[u8]) -> Self {
        self.0.push(Entry::File { name: name.to_string(), mode, body: body.to_vec() });
        self
    }

    #[must_use]
    pub fn link(mut self, name: &str, target: &str) -> Self {
        self.0.push(Entry::Link { name: name.to_string(), target: target.to_string() });
        self
    }

    pub fn bytes(self) -> ZipResult<Vec<u8>> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for entry in self.0 {
            match entry {
                Entry::Dir(name) => zip.add_directory(name, SimpleFileOptions::default())?,
                Entry::File { name, mode, body } => {
                    zip.start_file(name, SimpleFileOptions::default().unix_permissions(mode))?;
                    zip.write_all(&body)?;
                }
                Entry::Link { name, target } => zip.add_symlink(name, target, SimpleFileOptions::default())?,
            }
        }
        Ok(zip.finish()?.into_inner())
    }
}

/// A listing with a Stable build of `version` for `platform` at `url`, and the other platforms' at addresses that
/// aren't there.
pub fn listing(version: Version, platform: Platform, url: &str) -> Vec<u8> {
    let others =
        [Platform::MacArm64, Platform::Linux64, Platform::Win64].into_iter().filter(|other| *other != platform);
    let builds: Vec<_> = others
        .map(|other| json!({ "platform": other.listed_as(), "url": format!("{url}-{}", other.listed_as()) }))
        .chain([json!({ "platform": platform.listed_as(), "url": url })])
        .collect();
    let stable = json!({ "channel": "Stable", "version": version.to_string(), "downloads": { "chrome": builds } });
    json!({ "channels": { "Stable": stable } }).to_string().into_bytes()
}

/// The builds the real browser's test starts, from Google, in the workspace's `target/tmp`, which CI caches by Stable's
/// version. Each platform's are in a folder named for it, so a Linux container given a Mac's checkout starts Linux's.
/// `None` where Chrome for Testing has no build.
pub fn builds_for_tests() -> Option<Builds> {
    let source = Source::googles()?;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/chrome-for-testing");
    Some(Builds::new(dir.join(source.platform.listed_as()), source))
}

/// The stand-in records each start and command before answering. While it writes, even the last UTF-8
/// character can be incomplete, so only decode lines that end in a newline.
pub fn stand_in_record(path: &Path) -> io::Result<Vec<Value>> {
    let bytes = match std::fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        read => read?,
    };
    bytes
        .split_inclusive(|byte| *byte == b'\n')
        .take_while(|line| line.ends_with(b"\n"))
        .map(|line| serde_json::from_slice(line).map_err(Into::into))
        .collect()
}

#[test]
fn the_record_shows_each_command_once_its_line_is_complete() {
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("standin-record.jsonl");
    assert!(stand_in_record(&path).unwrap().is_empty());

    let first = json!({"method": "Page.enable"});
    let second = json!({"title": "café"});
    let lines = format!("{first}\n{second}\n");
    for end in first.to_string().len() + 1..lines.len() {
        fs::write(&path, &lines.as_bytes()[..end]).unwrap();
        assert_eq!(stand_in_record(&path).unwrap(), std::slice::from_ref(&first));
    }
    fs::write(&path, lines).unwrap();
    assert_eq!(stand_in_record(&path).unwrap(), [first, second]);

    fs::write(&path, "{\n").unwrap();
    assert!(stand_in_record(&path).is_err());
}
