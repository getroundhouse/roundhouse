use std::fs;
use std::path::Path;

use crate::error::{At, Error};
use crate::git::{Git, Settings};
use crate::pin::{Commit, Kept, Release};

/// `None` when there's no such tag.
pub(crate) fn tagged(git: &Git, dir: &Path, upstream: &str, release: &Release) -> Result<Option<Commit>, Error> {
    let tag = format!("refs/tags/{release}");
    // An annotated tag is listed as itself and, with `^{}`, as the commit it tags.
    let peeled = format!("{tag}^{{}}");
    let listed = git.run(Settings::Persons, dir, ["ls-remote", upstream, &tag, &peeled])?;
    let commit = |name: &str| {
        (listed.lines())
            .filter_map(|line| line.split_once('\t'))
            .find_map(|(commit, listed)| (listed == name).then(|| Commit::new(commit)))
    };
    Ok(commit(&peeled).or_else(|| commit(&tag)))
}

/// Fetches what `kept` keeps of `commit` from `upstream` into `into`, without its history or the rest of its files.
pub(crate) fn fetch(git: &Git, upstream: &str, commit: &Commit, kept: &[Kept], into: &Path) -> Result<(), Error> {
    fs::create_dir_all(into).at(into)?;
    git.run(Settings::Isolated, into, ["init", "-q"])?;
    // Patterns, as `.gitignore` writes them, so a file and a folder are each named from the top.
    let mut sparse = vec!["sparse-checkout".to_string(), "set".to_string(), "--no-cone".to_string()];
    sparse.extend(kept.iter().filter_map(|path| match path {
        Kept::Whole(path) => Some(format!("/{path}")),
        Kept::LeftOut(_) => None,
    }));
    git.run(Settings::Isolated, into, sparse)?;
    let fetch = ["fetch", "-q", "--depth", "1", "--filter=blob:none", upstream, commit.as_str()];
    git.run(Settings::Persons, into, fetch)?;
    // Persons', since the checkout fetches the kept files' contents from upstream.
    git.run(Settings::Persons, into, ["checkout", "-q", "FETCH_HEAD"])?;
    Ok(())
}
