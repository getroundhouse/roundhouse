//! That every image of the spec's screens is committed as Git LFS's pointer to it, as
//! `docs/decisions/screens-in-lfs.md` says. On a machine without git-lfs, `git add` commits the image itself, and says
//! nothing, so it's checked in what's staged, which is what a commit takes, rather than in the files checked out.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};

/// Where the images are, from the repo root.
const SCREENS: &str = "docs/spec/screens";
/// How a pointer starts.
const POINTER: &[u8] = b"version https://git-lfs.github.com/spec/v1\n";

#[test]
fn every_screen_is_committed_as_a_pointer() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let staged = git(&root, &["ls-files", "--stage", "-z", "--", SCREENS]);
    // Each entry is `<mode> <object> <stage>\t<path>`.
    let images: Vec<(&str, &str)> = staged
        .split('\0')
        .filter_map(|entry| entry.split_once('\t'))
        .filter(|(_, path)| Path::new(path).extension().is_some_and(|extension| extension == "png"))
        .map(|(meta, path)| (meta.split(' ').nth(1).unwrap(), path))
        .collect();
    assert!(!images.is_empty(), "git staged no images in {SCREENS}");

    let not_pointers: Vec<&str> = images
        .iter()
        .zip(contents(&root, images.iter().map(|(object, _)| *object)))
        .filter(|(_, bytes)| !bytes.starts_with(POINTER))
        .map(|((_, path), _)| *path)
        .collect();
    assert!(
        not_pointers.is_empty(),
        "These are staged as the images themselves, rather than as Git LFS's pointers to them, which happens when \
         git-lfs isn't installed. Install it, run `git lfs install`, then `git add --renormalize {SCREENS}`:\n{}",
        not_pointers.join("\n")
    );
}

/// What git prints for `args`, run in `root`.
fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git").arg("-C").arg(root).args(args).output().expect("running git");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

/// Each of `objects`' contents, in order, from one `git cat-file --batch`.
fn contents<'a>(root: &Path, objects: impl Iterator<Item = &'a str>) -> Vec<Vec<u8>> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("running git cat-file");
    let objects: Vec<&str> = objects.collect();
    let count = objects.len();
    let asked = objects.join("\n") + "\n";
    // Written from another thread, since git answers as it reads, and would stop once the pipe back to here was full.
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(asked.as_bytes()).unwrap());
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut all = Vec::with_capacity(count);
    for _ in 0..count {
        // Each answer is `<object> <type> <size>\n`, the contents, and a newline.
        let mut header = String::new();
        out.read_line(&mut header).unwrap();
        let size: usize = header.split_whitespace().nth(2).and_then(|size| size.parse().ok()).unwrap_or_else(|| {
            panic!("git cat-file answered {header:?}");
        });
        let mut bytes = vec![0; size + 1];
        out.read_exact(&mut bytes).unwrap();
        bytes.truncate(size);
        all.push(bytes);
    }
    writer.join().unwrap();
    assert!(child.wait().unwrap().success(), "git cat-file failed");
    all
}
