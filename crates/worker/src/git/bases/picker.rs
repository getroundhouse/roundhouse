use std::path::Path;
use std::time::Duration;

use process::Environment;
use protocol::client::ApiError;
use protocol::comparison::{BaseChoices, LocalBase};
use protocol::model::CommitId;

use crate::git::{Worktrees, git, git_error, git_ok, git_ok_bytes, nul_separated};

// Allow for a large history or a worker making another worktree, but bound the wait on Git and its hooks.
pub(super) const WITHIN: Duration = Duration::from_secs(15);

// Keep each group searchable even when another has thousands of matches.
const PER_GROUP: usize = 100;
const HEADS: &str = "refs/heads/";
const REMOTES: &str = "refs/remotes/";
const ORIGIN: &str = "refs/remotes/origin/";
const TAGS: &str = "refs/tags/";

pub(crate) async fn choices(given: &Environment, worktree: &Path, query: &str) -> Result<BaseChoices, ApiError> {
    let given = offline(given);
    tokio::time::timeout(WITHIN, async {
        let _reading = Worktrees::of(&given, worktree).await?.reading().await?;
        read(&given, worktree, Some(query.trim())).await
    })
    .await
    .map_err(|_| git_error("Reading comparison bases timed out."))?
}

// A partial clone can fetch missing objects on a read. Count the real parents even if a replace ref hides a fork.
pub(in crate::git) fn offline(given: &Environment) -> Environment {
    given.clone().with("GIT_NO_LAZY_FETCH", "1").with("GIT_NO_REPLACE_OBJECTS", "1")
}

/// The caller holds the worktrees for reading. Update only needs the default and its local branch.
pub(super) async fn read(given: &Environment, worktree: &Path, query: Option<&str>) -> Result<BaseChoices, ApiError> {
    let mut args = vec!["for-each-ref", "--format=%(refname)%00%(objectname)%00%(symref)", HEADS, REMOTES];
    if query.is_some() {
        args.push(TAGS);
    }
    let listed = git_ok_bytes(given, worktree, &args).await?;
    // for-each-ref sorts by full refname, so we can search its output in place.
    let mut refs = Vec::new();
    let mut origin = None;
    for line in listed.split(|&byte| byte == b'\n') {
        // A lossy conversion could name a different branch.
        let Ok(line) = str::from_utf8(line) else { continue };
        let Some((name, rest)) = line.split_once('\0') else { continue };
        let Some((id, target)) = rest.split_once('\0') else { continue };
        if name == "refs/remotes/origin/HEAD" {
            origin = target.strip_prefix(ORIGIN);
        } else if target.is_empty() {
            refs.push((name, id));
        }
    }

    let mut choices = BaseChoices::default();
    if let Some(query) = query {
        let query = query.to_lowercase();
        let matches = |prefix| {
            refs.iter()
                .filter_map(|(name, _)| name.strip_prefix(prefix))
                .filter(|name| !name.starts_with('-') && (query.is_empty() || name.to_lowercase().contains(&query)))
                .take(PER_GROUP)
                .map(str::to_owned)
                .collect()
        };
        choices.branches = matches(HEADS);
        choices.remotes = matches(REMOTES);
        choices.tags = matches(TAGS);
        choices.commit = commit(given, worktree, &query).await?;
    }

    let tip = |prefix: &str, branch: &str| {
        let key = format!("{prefix}{branch}");
        let index = refs.binary_search_by_key(&key.as_str(), |&(name, _)| name).ok()?;
        Some(refs[index].1)
    };
    let remote = origin.into_iter().chain(["main", "master"]).find_map(|branch| Some((branch, tip(ORIGIN, branch)?)));
    if let Some((branch, upstream)) = remote {
        choices.default = Some(format!("origin/{branch}"));
        if let Some(head) = tip(HEADS, branch) {
            choices.local = Some(local(given, worktree, branch, head, upstream).await?);
        }
    } else {
        // A linked workspace's own HEAD usually names its feature branch.
        let main = git(given, worktree, &["symbolic-ref", "--quiet", "main-worktree/HEAD"]).await?;
        choices.default = main
            .stdout
            .trim()
            .strip_prefix(HEADS)
            .into_iter()
            .chain(["main", "master"])
            .find(|branch| tip(HEADS, branch).is_some())
            .map(str::to_owned);
    }
    Ok(choices)
}

async fn local(
    given: &Environment,
    worktree: &Path,
    branch: &str,
    head: &str,
    upstream: &str,
) -> Result<LocalBase, ApiError> {
    let range = format!("{head}...{upstream}");
    let counts = git_ok(given, worktree, &["rev-list", "--left-right", "--count", &range, "--"]).await?;
    let mut counts = counts.split_whitespace();
    let mut count =
        || counts.next().and_then(|n| n.parse().ok()).ok_or_else(|| git_error("Git couldn't count the commits apart."));
    let (ahead, behind) = (count()?, count()?);

    // A bare repository's HEAD can have a %(worktreepath) without any checkout.
    let listed = git_ok_bytes(given, worktree, &["worktree", "list", "--porcelain", "-z"]).await?;
    let field = format!("branch {HEADS}{branch}");
    let in_use = nul_separated(&listed).any(|part| part == field.as_bytes());
    Ok(LocalBase {
        branch: branch.to_owned(),
        head: CommitId::from(head),
        upstream: CommitId::from(upstream),
        ahead,
        behind,
        in_use,
    })
}

pub(in crate::git) async fn commit(
    given: &Environment,
    worktree: &Path,
    query: &str,
) -> Result<Option<CommitId>, ApiError> {
    if !(4..=64).contains(&query.len()) || !query.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(None);
    }
    // A hex branch or tag can shadow an abbreviated object ID in a revision expression.
    let found = git_ok(given, worktree, &["rev-parse", &format!("--disambiguate={query}")]).await?;
    let mut ids = found.lines();
    let (Some(id), None) = (ids.next(), ids.next()) else { return Ok(None) };
    let kind = git_ok(given, worktree, &["cat-file", "-t", id]).await?;
    Ok((kind.trim() == "commit").then(|| CommitId::from(id)))
}
