use github::{Headed, HeadsAsk};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    Branch, BranchName, Branches, GithubRepositoryName, Head, Local, PrState, RepoUrl, Upstream, Workspace,
};

#[derive(Debug, PartialEq, Eq)]
pub(in crate::hub) enum Wanted {
    /// HEAD is detached, which `on` is `None` for, or the branch checked out is pushed nowhere yet, or only to another
    /// branch of the repository itself.
    Nothing { on: Option<BranchName> },
    /// The workspace's branches aren't known, so nothing is read or recorded: none known isn't none.
    NotKnown,
    /// The pull requests whose head is the branch on GitHub that `on`, the branch checked out, pushes to.
    Heads { on: BranchName, ask: HeadsAsk },
    /// Nothing that can be read, and why: the repository isn't on github.com, or `on` pushes somewhere that isn't.
    Unreadable { on: BranchName, error: ApiError },
    /// GitHub showed the project account no repository `repository`, saying `said`.
    Unseen { on: BranchName, repository: GithubRepositoryName, said: String },
}

#[derive(Debug)]
pub(in crate::hub) enum PullRequestsIn {
    Linked(OwnRepository),
    /// GitHub showed no connected account `repository`, which the address names, saying `said` to the first asked. So
    /// that's known without asking GitHub by that name, which nothing does before the project is linked.
    Unseen {
        repository: GithubRepositoryName,
        said: String,
    },
    Nowhere,
}

#[derive(Debug)]
pub(in crate::hub) struct OwnRepository {
    pub(in crate::hub) now: GithubRepositoryName,
    /// What the address it was linked by names, which a checkout's `origin` can still name after a rename.
    pub(in crate::hub) found_as: Option<GithubRepositoryName>,
}

/// A remote whose address isn't known is taken for the linked repository. An upstream of another name than the
/// branch's is where it was taken from, as `git switch -c next origin/main` leaves it, not where it's pushed, since git
/// pushes a branch to the branch of the same name, so it's pushed nowhere yet. *Unconfirmed.*
pub(in crate::hub) fn wanted(branches: Option<&Branches>, repository: &PullRequestsIn) -> Wanted {
    let Some(branches) = branches else { return Wanted::NotKnown };
    let Some(branch) = branches.checked_out() else {
        return Wanted::Nothing { on: None };
    };
    let on = branch.name.clone();
    let pushed = |upstream: &&Upstream| upstream.remote.as_str() != "." && upstream.name == branch.name;
    let Some(upstream) = branch.upstream.as_ref().filter(pushed) else {
        return Wanted::Nothing { on: Some(on) };
    };
    let OwnRepository { now: into, found_as } = match repository {
        PullRequestsIn::Linked(repository) => repository,
        PullRequestsIn::Unseen { repository, said } => {
            return Wanted::Unseen { on, repository: repository.clone(), said: said.clone() };
        }
        PullRequestsIn::Nowhere => {
            let error = ApiError::new(
                ErrorCode::Unavailable,
                "the repository isn't linked to one on github.com, so it has no pull request the hub can read",
            );
            return Wanted::Unreadable { on, error };
        }
    };
    let from = match upstream.address.as_ref().map(RepoUrl::on_github) {
        None => into.clone(),
        Some(Some(from)) if found_as.as_ref() == Some(&from) => into.clone(),
        Some(Some(from)) => from,
        Some(None) => {
            let error = ApiError::new(
                ErrorCode::Unavailable,
                format!("{on} is pushed to {}, which isn't on github.com", upstream.remote.as_str()),
            );
            return Wanted::Unreadable { on, error };
        }
    };
    Wanted::Heads { ask: HeadsAsk { repository: into.clone(), from, branch: upstream.name.clone() }, on }
}

/// An open one, or else the one at `known`, or else the newest whose head is where `branch` or its upstream is. GitHub
/// keeps the pull requests of a branch name used again, so a merged or closed one first seen now counts only if its
/// head is a commit the branch has.
pub(in crate::hub) fn chosen<'a>(headed: &'a [Headed], known: Option<&str>, branch: &Branch) -> Option<&'a Headed> {
    if let Some(open) = headed.iter().find(|pr| pr.state == PrState::Open) {
        return Some(open);
    }
    if let Some(known) = known.and_then(|known| headed.iter().find(|pr| pr.url == known)) {
        return Some(known);
    }
    let upstream = branch.upstream.as_ref().and_then(|upstream| upstream.tip.as_ref());
    headed.iter().find(|pr| pr.head == branch.tip || Some(&pr.head) == upstream)
}

/// Against the upstream where the pull request's head is the upstream's tip or the branch's. Otherwise the pull
/// request has a commit the worktree hasn't fetched.
pub(in crate::hub) fn local(head: &protocol::model::CommitId, branch: &Branch, uncommitted: u32) -> Local {
    let upstream = branch.upstream.as_ref();
    let apart = upstream.and_then(|upstream| upstream.apart).unwrap_or_default();
    if *head == branch.tip {
        return Local { uncommitted, ahead: 0, behind: 0 };
    }
    let (ahead, behind) = match upstream.and_then(|upstream| upstream.tip.as_ref()) {
        Some(tip) if tip == head => (apart.ahead, apart.behind),
        _ => (apart.ahead, apart.behind.max(1)),
    };
    Local { uncommitted, ahead, behind }
}

/// Whether the workspace's pull request was found on another branch than the one checked out. Not when nothing's been
/// found yet, when what's checked out isn't known or HEAD is detached, nor when none was found on no branch, which
/// checking out another doesn't change.
pub(in crate::hub) fn found_on_another_branch(workspace: &Workspace, branches: Option<&Branches>) -> bool {
    let Some(Head::Branch { name }) = branches.map(|branches| &branches.head) else { return false };
    let found_on_a_branch = workspace.pull_request_link.is_some() && workspace.pull_request_branch.is_some();
    let found = workspace.pull_request_linked().is_some() || found_on_a_branch;
    found && workspace.pull_request_branch.as_ref() != Some(name)
}
