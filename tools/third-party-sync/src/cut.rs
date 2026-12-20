use std::path::Path;
use std::{fs, io};

use toml::Table;

use crate::error::{At, Error};
use crate::files::{CopyPath, files_under, put};
use crate::members::members_cut;
use crate::pin::Kept;
use crate::reads::unkept;
use crate::targets::targets_cut;

/// Puts what `kept` keeps of upstream's `checkout` in `out`, as it is before our patches and notices. `manifest` is the
/// workspace manifest the kept crates are in.
pub(crate) fn cut(checkout: &Path, out: &Path, kept: &[Kept], manifest: &CopyPath) -> Result<(), Error> {
    let (mut whole, mut left_out) = (Vec::new(), Vec::new());
    for path in kept {
        match path {
            Kept::Whole(path) => whole.push(path.clone()),
            Kept::LeftOut(path) => left_out.push(path.clone()),
        }
    }
    for path in &whole {
        let source = path.under(checkout);
        match fs::symlink_metadata(&source) {
            Ok(there) if there.is_dir() => put(&source, &files_under(&source)?, &path.under(out))?,
            Ok(_) => put(checkout, std::slice::from_ref(path), out)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(Error::NotUpstream(path.clone())),
            Err(source_error) => return Err(Error::Io { path: source, source: source_error }),
        }
    }
    for path in &left_out {
        let gone = path.under(out);
        match fs::symlink_metadata(&gone) {
            Ok(there) if there.is_dir() => fs::remove_dir_all(&gone).at(&gone)?,
            Ok(there) if there.is_file() => fs::remove_file(&gone).at(&gone)?,
            Ok(_) | Err(_) => return Err(Error::NothingToLeaveOut(path.clone())),
        }
    }
    let crates: Vec<CopyPath> = whole.into_iter().filter(|path| path.under(out).join("Cargo.toml").is_file()).collect();
    for krate in &crates {
        let manifest = krate.under(out).join("Cargo.toml");
        let text = fs::read_to_string(&manifest).at(&manifest)?;
        let parsed: Table = text.parse().map_err(|source| Error::Toml { path: manifest.clone(), source })?;
        if let Some(cut_down) = targets_cut(krate, &krate.under(out), &text, &parsed)? {
            let header = "# Its targets are only those whose files the copy keeps.\n";
            fs::write(&manifest, String::from(header) + &cut_down).at(&manifest)?;
        }
    }
    // Its members are named from its folder, so a kept crate outside it can't be one.
    let folder = manifest.parent();
    let outside: Vec<CopyPath> = crates.iter().filter(|path| path.relative_to(&folder).is_none()).cloned().collect();
    if !outside.is_empty() {
        return Err(Error::NotMembers(outside));
    }
    let from_folder =
        |paths: &[CopyPath]| paths.iter().filter_map(|path| path.relative_to(&folder)).collect::<Vec<_>>();
    let (members, left_out) = (from_folder(&crates), from_folder(&left_out));
    let manifest = manifest.under(out);
    let text = fs::read_to_string(&manifest).at(&manifest)?;
    let parsed: Table = text.parse().map_err(|source| Error::Toml { path: manifest.clone(), source })?;
    let header = "# Its workspace lists only the packages the copy keeps.\n";
    fs::write(&manifest, String::from(header) + &members_cut(&text, &parsed, &members, &left_out)?).at(&manifest)?;
    let unread = unkept(out)?;
    if !unread.is_empty() {
        return Err(Error::ReadsUnkept(unread));
    }
    Ok(())
}
