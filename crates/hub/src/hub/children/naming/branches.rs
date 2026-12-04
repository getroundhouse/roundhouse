use protocol::model::{BranchName, Branches, CHILDREN, ChildWorktree, WorkName, Workspace};

/// How many numbers a taken name tries before giving up, which only a repository with that many worktrees of one name
/// reaches.
const TRIES: usize = 50;

#[derive(Debug, PartialEq, Eq)]
pub(in super::super) struct Try {
    pub(in super::super) branch: BranchName,
    pub(in super::super) path: String,
}

struct Starts {
    /// The workspace's folder, `euston/`. One made before branches went in a folder, which has the branch `euston`,
    /// names them beside it, as `euston--try-the-parser`, since git can't have `euston/…` beside `euston`.
    pub(super) new: String,
    pub(super) any: Vec<String>,
}

/// Each `None` while it isn't known, as before the worker has said them since the hub's cache was emptied.
pub(in super::super) struct Had<'a> {
    pub(in super::super) own: Option<&'a Branches>,
    pub(in super::super) others: &'a [(ChildWorktree, Option<Branches>)],
}

#[derive(Debug, PartialEq, Eq)]
pub(in super::super) struct NotKnown;

impl Starts {
    pub(super) fn of(workspace: &Workspace, own: Option<&Branches>) -> Result<Self, NotKnown> {
        let name = &workspace.name;
        let named = BranchName::from(name.as_str());
        let beside = workspace.branch == named || had(own.ok_or(NotKnown)?, &named);
        let (folder, flat) = (format!("{name}/"), format!("{name}--"));
        if beside {
            Ok(Self { new: flat.clone(), any: vec![folder, flat] })
        } else {
            Ok(Self { new: folder.clone(), any: vec![folder] })
        }
    }
}

/// In the folder of `.children/` named after the last part of `own`, the workspace's worktree, which is the folder a
/// worker checks. That part is the workspace's name, except for a workspace with its own machine, whose worktree is
/// its repository's folder. Spelled with the last separator in `own`, so it reads as a path on the worker's system,
/// whatever system the hub runs on.
pub(in super::super) fn child_path(own: &str, work: &str) -> String {
    let own = own.trim_end_matches(['/', '\\']);
    let (beside, folder, separator) = match own.rfind(['/', '\\']) {
        Some(at) => (&own[..=at], &own[at + 1..], &own[at..=at]),
        None => ("", own, "/"),
    };
    format!("{beside}{CHILDREN}{separator}{folder}{separator}{work}")
}

fn numbered(work: &str, place: impl Fn(&str) -> Try) -> Vec<Try> {
    (1..=TRIES).map(|n| if n == 1 { place(work) } else { place(&format!("{work}-{n}")) }).collect()
}

pub(in super::super) fn new_branches(
    workspace: &Workspace,
    branches: Option<&Branches>,
    own: &str,
    name: &WorkName,
) -> Result<Vec<Try>, NotKnown> {
    let start = Starts::of(workspace, branches)?.new;
    Ok(numbered(name.as_str(), |work| Try {
        branch: BranchName::from(format!("{start}{work}")),
        path: child_path(own, work),
    }))
}

/// `None` if `branch` isn't one of the workspace's branches, and [`NotKnown`] where it isn't by what's known, and
/// what a worktree has had isn't.
pub(in super::super) fn places_of_its(
    workspace: &Workspace,
    branches: &Had<'_>,
    own: &str,
    branch: &BranchName,
) -> Result<Option<Vec<Try>>, NotKnown> {
    // Its folder is its whatever its own worktree has had, which says only whether those beside its name are too.
    let folder = || vec![format!("{}/", workspace.name)];
    let starts = Starts::of(workspace, branches.own).map_or_else(|NotKnown| folder(), |starts| starts.any);
    let after = starts.iter().find_map(|start| branch.as_str().strip_prefix(start.as_str()));
    let recorded = workspace.branch == *branch || branches.others.iter().any(|(other, _)| other.branch == *branch);
    let worktrees = std::iter::once(branches.own).chain(branches.others.iter().map(|(_, had)| had.as_ref()));
    if after.is_none() && !recorded && !had_by_any(worktrees, branch)? {
        return Ok(None);
    }
    // One name, so a worktree is never made inside another, as `euston/x/y`'s would be inside `euston/x`'s.
    let work = after.unwrap_or(branch.as_str()).replace('/', "-");
    Ok(Some(numbered(&work, |work| Try { branch: branch.clone(), path: child_path(own, work) })))
}

fn had_by_any<'a>(each: impl Iterator<Item = Option<&'a Branches>>, branch: &BranchName) -> Result<bool, NotKnown> {
    let mut all_known = true;
    for branches in each {
        let Some(branches) = branches else {
            all_known = false;
            continue;
        };
        if had(branches, branch) {
            return Ok(true);
        }
    }
    if all_known { Ok(false) } else { Err(NotKnown) }
}

fn had(branches: &Branches, branch: &BranchName) -> bool {
    branches.had.iter().any(|had| had.name == *branch)
}
