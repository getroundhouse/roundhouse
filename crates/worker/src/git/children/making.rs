use std::path::{Component, Path};

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{CHILDREN, CommitId};
use protocol::worker::ChildBranch;

use super::super::removal::remove_part_made;
use super::super::{
    branches, commit_of, exists, made_there, make_on_branch, make_on_new_branch, ref_exists, valid_branch_name,
};

/// Returns the commit it has checked out. One there already on the branch asked for counts as made, as by this ask
/// heard before. The caller has `path` to itself.
pub(crate) async fn add_child_worktree(
    given: &Environment,
    own: &Path,
    path: &Path,
    on: &ChildBranch,
    warnings: &mut Vec<String>,
) -> Result<CommitId, ApiError> {
    in_its_folder(own, path)?;
    let branch = match on {
        ChildBranch::New { branch, .. } | ChildBranch::Existing { branch } => branch,
    };
    // In the workspace's own worktree, so `HEAD` is the commit it has checked out.
    valid_branch_name(given, own, branch).await?;
    let had = branches::checked_out(given, path).await;
    let stopped_part_way = remove_part_made(given, own, path).await?;
    // A folder that's a worktree itself, as one made by hand, would have this one made inside it, and removed with it.
    let inside_another = match path.parent() {
        Some(folder) => exists(&folder.join(".git")).await,
        None => false,
    };
    if inside_another || (!stopped_part_way && exists(path).await && !made_there(given, own, path, branch).await) {
        return Err(ApiError::new(ErrorCode::NameTaken, format!("{} is taken", path.display())));
    }
    if !exists(path).await {
        // On the branch git had checked out before it was stopped, rather than refusing that as a new branch taken.
        let checked_out_before = ChildBranch::Existing { branch: branch.clone() };
        let reuse_branch = stopped_part_way
            && had.as_ref() == Some(branch)
            && ref_exists(given, own, &format!("refs/heads/{branch}")).await?;
        match if reuse_branch { &checked_out_before } else { on } {
            ChildBranch::New { branch, base } => {
                make_on_new_branch(given, own, branch, Some(base.as_str()), path, warnings).await?;
            }
            ChildBranch::Existing { branch } => make_on_branch(given, own, branch, path, warnings).await?,
        }
    }
    commit_of(given, path, "HEAD")
        .await?
        .ok_or_else(|| ApiError::new(ErrorCode::Worker, format!("{} has no commit checked out", path.display())))
}

/// Refuses a `path` outside the workspace's folder of `.children/`, so a hub can't have a worktree made in another
/// workspace's folder, inside another worktree, or where archiving moves worktrees aside.
fn in_its_folder(own: &Path, path: &Path) -> Result<(), ApiError> {
    let folder = own.parent().unwrap_or(own).join(CHILDREN).join(own.file_name().unwrap_or_default());
    let named =
        |part: Component<'_>| matches!(part, Component::Normal(name) if !name.to_string_lossy().starts_with('.'));
    let mut inside = path.strip_prefix(&folder).map(Path::components).into_iter().flatten();
    if !inside.next().is_some_and(named) || inside.next().is_some() {
        let refused = format!("{} isn't where one of this workspace's other worktrees goes", path.display());
        return Err(ApiError::new(ErrorCode::InvalidRequest, refused));
    }
    Ok(())
}
