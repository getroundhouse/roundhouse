//! A changed file says it was changed, as Apache-2.0 asks of one.

use std::fs;
use std::path::Path;

use crate::error::{At, Error};
use crate::files::{CopyPath, files_under};
use crate::pin::{NOTICE_END, NOTICE_START, Pin};

/// Without any copy's notice, or `None` when it has none. A patch offered upstream has none.
pub(crate) fn without_notices(text: &[u8]) -> Option<Vec<u8>> {
    let (start, end) = (memchr::memmem::Finder::new(NOTICE_START), memchr::memmem::Finder::new(NOTICE_END));
    start.find(text)?;
    let (mut out, mut found) = (Vec::with_capacity(text.len()), false);
    for line in text.split_inclusive(|&byte| byte == b'\n') {
        if start.find(line).is_some_and(|at| end.find(&line[at..]).is_some()) {
            found = true;
        } else {
            out.extend_from_slice(line);
        }
    }
    found.then_some(out)
}

/// Puts the pin's notice on each `.rs` and `.toml` file in `dir` that differs from `base`, and takes it off the rest.
pub(crate) fn stamp_notices(pin: &Pin, dir: &Path, base: &Path) -> Result<(), Error> {
    let notice = pin.notice();
    for path in files_under(dir)? {
        let Some(prefix) = comment_prefix(&path) else { continue };
        let file = path.under(dir);
        if !fs::symlink_metadata(&file).at(&file)?.is_file() {
            continue;
        }
        let raw = fs::read(&file).at(&file)?;
        let clean = without_notices(&raw).unwrap_or_else(|| raw.clone());
        let expected = if changed_from_base(pin, &path, &clean, base)? {
            let mut stamped = format!("{prefix}{notice}\n").into_bytes();
            stamped.extend_from_slice(&clean);
            stamped
        } else {
            clean
        };
        if raw != expected {
            fs::write(&file, expected).at(&file)?;
        }
    }
    Ok(())
}

pub(crate) fn wrong_notices(pin: &Pin, copy: &Path, files: &[CopyPath], base: &Path) -> Result<Vec<CopyPath>, Error> {
    let notice = pin.notice();
    let mut wrong = Vec::new();
    for path in files {
        let Some(prefix) = comment_prefix(path) else { continue };
        let file = path.under(copy);
        if !fs::symlink_metadata(&file).at(&file)?.is_file() {
            continue;
        }
        let raw = fs::read(&file).at(&file)?;
        let stripped = without_notices(&raw);
        if stripped.is_none() && copy == base && *path != pin.manifest {
            continue;
        }
        let clean = stripped.as_deref().unwrap_or(&raw);
        let ok = if changed_from_base(pin, path, clean, base)? {
            let line = format!("{prefix}{notice}\n");
            raw.starts_with(line.as_bytes()) && &raw[line.len()..] == clean
        } else {
            stripped.is_none()
        };
        if !ok {
            wrong.push(path.clone());
        }
    }
    Ok(wrong)
}

fn comment_prefix(path: &CopyPath) -> Option<&'static str> {
    match Path::new(path.as_str()).extension().and_then(|ext| ext.to_str()) {
        Some("rs") => Some("// "),
        Some("toml") => Some("# "),
        _ => None,
    }
}

/// The workspace manifest always is, since the copy lists only the packages it keeps.
fn changed_from_base(pin: &Pin, path: &CopyPath, clean: &[u8], base: &Path) -> Result<bool, Error> {
    if *path == pin.manifest {
        return Ok(true);
    }
    let base_file = path.under(base);
    if !fs::symlink_metadata(&base_file).is_ok_and(|meta| meta.is_file()) {
        return Ok(true);
    }
    Ok(fs::read(&base_file).at(&base_file)? != clean)
}
