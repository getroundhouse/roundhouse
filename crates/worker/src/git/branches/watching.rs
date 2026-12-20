use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use process::Environment;
use protocol::client::ApiError;
use protocol::model::{Apart, Branch, BranchName, Branches, CommitId, Head, RemoteName, RepoUrl, Upstream};

use super::super::{commit_of, exists, git, git_error, git_ok};

/// Fields split by NUL, which git can't put in a name.
const LOCAL_FORMAT: &str = "%(refname)%00%(objectname)%00%(upstream)%00%(upstream:remotename)%00%(upstream:remoteref)\
                            %00%(upstream:track,nobracket)";
const TIP_FORMAT: &str = "%(refname)%00%(objectname)";

/// Both with links followed, as the filesystem names a file that changes in them.
pub(crate) struct Places {
    pub(super) git_dir: PathBuf,
    pub(super) common_dir: PathBuf,
}

pub(crate) struct Read {
    pub(crate) branches: Branches,
    pub(super) refs: Vec<PathBuf>,
}

/// A directory to watch, and whether what's in the directories inside it counts too.
pub(crate) struct Watched {
    pub(crate) directory: PathBuf,
    pub(crate) deep: bool,
}

pub(crate) async fn places(given: &Environment, worktree: &Path) -> Result<Places, ApiError> {
    let found = git_ok(given, worktree, &["rev-parse", "--git-dir", "--git-common-dir"]).await?;
    let mut lines = found.lines();
    let (Some(git_dir), Some(common_dir)) = (lines.next(), lines.next()) else {
        return Err(git_error(format!("git didn't say where {}'s repository is", worktree.display())));
    };
    // Relative to the worktree when git prints them that way, and joining an absolute path replaces what's before it.
    let (git_dir, common_dir) = (worktree.join(git_dir), worktree.join(common_dir));
    let real = tokio::task::spawn_blocking(move || {
        Ok::<_, std::io::Error>((git_dir.canonicalize()?, common_dir.canonicalize()?))
    });
    match real.await {
        Ok(Ok((git_dir, common_dir))) => Ok(Places { git_dir, common_dir }),
        Ok(Err(e)) => Err(git_error(format!("finding {}'s repository: {e}", worktree.display()))),
        Err(e) => Err(git_error(format!("finding {}'s repository stopped: {e}", worktree.display()))),
    }
}

pub(crate) async fn read_now(given: &Environment, worktree: &Path) -> Result<Branches, ApiError> {
    Ok(read(given, worktree, &places(given, worktree).await?).await?.branches)
}

pub(crate) async fn checked_out(given: &Environment, worktree: &Path) -> Option<BranchName> {
    if !exists(&worktree.join(".git")).await {
        return None;
    }
    let symbolic = git(given, worktree, &["symbolic-ref", "--quiet", "HEAD"]).await.ok()?;
    if !symbolic.status.success() {
        return None;
    }
    symbolic.stdout.trim().strip_prefix("refs/heads/").map(BranchName::from)
}

pub(crate) async fn read(given: &Environment, worktree: &Path, places: &Places) -> Result<Read, ApiError> {
    let format = format!("--format={LOCAL_FORMAT}");
    let listing = ["for-each-ref", &format, "refs/heads/"];
    // Side by side, since none of them changes anything, and taken in this order, so which fails doesn't depend on
    // which git finishes first.
    let (head, reflog, rebasing, listed) = tokio::join!(
        head(given, worktree),
        git(given, worktree, &["reflog", "show", "--format=%gs", "HEAD", "--"]),
        rebasing(places),
        git_ok(given, worktree, &listing),
    );
    let head = head?;
    // Without a reflog, as in a repository that keeps none or on a branch with no commits yet, only the branch checked
    // out is known.
    let reflog = reflog?;
    let mut names = if reflog.status.success() { left(&reflog.stdout) } else { BTreeSet::new() };
    if let Head::Branch { name } = &head {
        names.insert(name.clone());
    }
    names.extend(rebasing);
    let listed = listed?;
    let had_it = |fields: &Vec<String>| {
        let name = fields.first().and_then(|name| name.strip_prefix("refs/heads/"));
        name.is_some_and(|name| names.contains(&BranchName::from(name)))
    };
    let local: Vec<Vec<String>> = fields(&listed).filter(had_it).collect();
    let upstreams: Vec<&str> =
        local.iter().filter_map(|fields| fields.get(2)).map(String::as_str).filter(|name| !name.is_empty()).collect();
    let remotes = local.iter().filter_map(|fields| fields.get(3));
    let (tips, addresses) =
        tokio::join!(upstream_tips(given, worktree, &upstreams), addresses(given, worktree, remotes));
    let (tips, addresses) = (tips?, addresses?);
    let each = local.iter().filter_map(|fields| branch(fields, &tips, &addresses)).collect();
    let refs = local.iter().filter_map(|fields| fields.first()).map(String::as_str).chain(upstreams);
    // A part at a time, since `/` doesn't part a path that starts `\\?\`, as one on Windows does once its links are
    // followed.
    let refs = refs.map(|name| name.split('/').fold(places.common_dir.clone(), |file, part| file.join(part))).collect();
    Ok(Read { branches: Branches { head, had: each }, refs })
}

/// The directories to watch for changes to branches, but not what's in the repository's own directories, which hold
/// every other worktree's files and git's objects.
pub(crate) fn watched(places: &Places) -> [Watched; 4] {
    let (git_dir, common_dir) = (&places.git_dir, &places.common_dir);
    [
        Watched { directory: git_dir.clone(), deep: true },
        Watched { directory: common_dir.clone(), deep: false },
        Watched { directory: common_dir.join("refs"), deep: true },
        Watched { directory: common_dir.join("reftable"), deep: false },
    ]
}

/// Whether git writing `file` may have changed what `read` found. A directory a read ref is in counts, since packing
/// refs takes it away, and git makes it again sooner than inotify can watch what's in it. Not the index, which every
/// `git status` rewrites, nor a branch the worktree hasn't had, which the worktree gets only by checking it out.
pub(crate) fn matters(places: &Places, read: Option<&Read>, file: &Path) -> bool {
    if let Ok(own) = file.strip_prefix(&places.git_dir) {
        return own == Path::new("HEAD") || own == Path::new("logs").join("HEAD") || own.starts_with("reftable");
    }
    let Ok(shared) = file.strip_prefix(&places.common_dir) else { return false };
    let in_refs = shared.starts_with("refs") && shared != Path::new("refs");
    shared == Path::new("config")
        || shared == Path::new("packed-refs")
        || shared.starts_with("reftable")
        || read.is_some_and(|read| read.refs.iter().any(|read| read == file || (in_refs && read.starts_with(file))))
}

async fn head(given: &Environment, worktree: &Path) -> Result<Head, ApiError> {
    let symbolic = git(given, worktree, &["symbolic-ref", "--quiet", "HEAD"]).await?;
    if symbolic.status.success() {
        let target = symbolic.stdout.trim();
        let name = target.strip_prefix("refs/heads/").ok_or_else(|| git_error(format!("HEAD is {target}")))?;
        return Ok(Head::Branch { name: BranchName::from(name) });
    }
    // 1 is git's word for a HEAD that's detached, and anything else is a failure.
    if symbolic.status.code() != Some(1) {
        return Err(git_error(format!("git couldn't say what's checked out: {}", symbolic.stderr)));
    }
    let commit = commit_of(given, worktree, "HEAD").await?.ok_or_else(|| git_error("HEAD is detached at no commit"))?;
    Ok(Head::Detached { commit })
}

/// The branch a rebase under way will go back to. HEAD is detached until it does, and nothing in the reflog names
/// that branch until then, unless the worktree left it before.
async fn rebasing(places: &Places) -> Vec<BranchName> {
    let notes = ["rebase-merge", "rebase-apply"].map(|under_way| places.git_dir.join(under_way).join("head-name"));
    let read = tokio::task::spawn_blocking(move || notes.map(|note| std::fs::read_to_string(note).unwrap_or_default()));
    let notes = read.await.unwrap_or_default();
    notes.iter().filter_map(|note| note.trim().strip_prefix("refs/heads/").map(BranchName::from)).collect()
}

/// Every branch the reflog's subjects say the worktree left. A subject names what it moved to as asked, so
/// `git checkout --detach main` says it moved to `main`, so a branch counts only once left. Leaving a detached HEAD
/// names a commit, which [`read`] finds no branch for.
pub(super) fn left(subjects: &str) -> BTreeSet<BranchName> {
    let names = subjects.lines().filter_map(|subject| {
        let (from, _) = subject.strip_prefix("checkout: moving from ")?.split_once(" to ")?;
        Some(BranchName::from(from))
    });
    names.collect()
}

fn fields(listed: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    listed.lines().map(|line| line.split('\0').map(str::to_string).collect())
}

/// A name is a pattern to git, which also matches the refs below it, so only an exact match is kept. None are asked
/// for no upstreams, which git would take as every ref.
async fn upstream_tips(
    given: &Environment,
    worktree: &Path,
    upstreams: &[&str],
) -> Result<HashMap<String, CommitId>, ApiError> {
    if upstreams.is_empty() {
        return Ok(HashMap::new());
    }
    let format = format!("--format={TIP_FORMAT}");
    let args: Vec<&str> = ["for-each-ref", format.as_str()].into_iter().chain(upstreams.iter().copied()).collect();
    let tips = fields(&git_ok(given, worktree, &args).await?)
        .filter_map(|fields| Some((fields.first()?.clone(), CommitId::from(fields.get(1)?.as_str()))))
        .filter(|(name, _)| upstreams.contains(&name.as_str()))
        .collect();
    Ok(tips)
}

async fn addresses<'a>(
    given: &Environment,
    worktree: &Path,
    remotes: impl Iterator<Item = &'a String>,
) -> Result<HashMap<String, RepoUrl>, ApiError> {
    let remotes: BTreeSet<&String> = remotes.filter(|remote| !remote.is_empty() && remote.as_str() != ".").collect();
    let mut addresses = HashMap::new();
    for remote in remotes {
        let read = git(given, worktree, &["remote", "get-url", "--", remote]).await?;
        let address = read.status.success().then(|| RepoUrl::without_credential(read.stdout.trim())).flatten();
        if let Some(address) = address {
            addresses.insert(remote.clone(), address);
        }
    }
    Ok(addresses)
}

fn branch(fields: &[String], tips: &HashMap<String, CommitId>, addresses: &HashMap<String, RepoUrl>) -> Option<Branch> {
    let [refname, tip, upstream, remote, remote_ref, track] = fields else { return None };
    let upstream = (!upstream.is_empty() && !remote.is_empty() && !remote_ref.is_empty()).then(|| {
        let tip = tips.get(upstream).cloned();
        Upstream {
            remote: RemoteName::from(remote.as_str()),
            name: BranchName::from(remote_ref.trim_prefix("refs/heads/")),
            apart: tip.as_ref().and_then(|_| apart(track)),
            tip,
            address: addresses.get(remote).cloned(),
        }
    });
    let name = BranchName::from(refname.strip_prefix("refs/heads/")?);
    Some(Branch { name, tip: CommitId::from(tip.as_str()), upstream })
}

/// How far a branch is from its upstream, read from `%(upstream:track,nobracket)`: empty at one commit, `ahead 2`,
/// `behind 1` or `ahead 2, behind 1` apart, and `gone` once the upstream is. `None` for that, and for what git didn't
/// write as it does.
pub(super) fn apart(track: &str) -> Option<Apart> {
    let mut apart = Apart::default();
    for part in track.split(", ").filter(|part| !part.is_empty()) {
        match part.split_once(' ')? {
            ("ahead", count) => apart.ahead = count.parse().ok()?,
            ("behind", count) => apart.behind = count.parse().ok()?,
            _ => return None,
        }
    }
    Some(apart)
}
