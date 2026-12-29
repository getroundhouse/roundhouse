use std::fmt;

/// Jobs of a kind are counted in the [`Jobs`](super::Jobs) they run in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum JobKind {
    ReadOwnPullRequests,
    WaitForGithubSignIn,
    LookUpModels,
    PreflightModels,
    ReadWorkspaceChanges,
    FirstTitle,
    CheckTitle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AskedAgain {
    /// It isn't started, as [`NotStarted::KeyBusy`](super::NotStarted::KeyBusy) says.
    Refused,
    /// It runs once more after the one running has ended, however often it was asked for meanwhile, as the last one
    /// asked for.
    RunsOnceMore,
}

impl JobKind {
    #[expect(clippy::match_same_arms, reason = "each kind's number has its own reason, which two can come to")]
    pub(crate) fn at_once(self) -> usize {
        match self {
            // One for each token, of which a hub has a few, and each reads every workspace due as it together, so a
            // token's read that hangs holds up no other's. Each starts at most one worker, for a machine's token.
            Self::ReadOwnPullRequests => 4,
            // A few let a second client or account sign in at once, without a client that keeps starting them having
            // the hub ask GitHub after many for their codes' fifteen minutes. *Unconfirmed.*
            Self::WaitForGithubSignIn => 4,
            // A preflight can wait for a CLI download. Leave service calls their own slots meanwhile.
            Self::LookUpModels | Self::PreflightModels => 4,
            // Each waits on its own workspace's worker, so one that hangs holds up no other, and a read refused would
            // leave its changes as of an older read.
            Self::ReadWorkspaceChanges => usize::MAX,
            // Include titles waiting for a call slot or a workspace's next check.
            Self::FirstTitle | Self::CheckTitle => 64,
        }
    }

    #[expect(clippy::match_same_arms, reason = "each kind's answer has its own reason, which two can come to")]
    pub(super) fn asked_again(self) -> AskedAgain {
        match self {
            // Whatever decides what's due passes over a token whose read is running, and lists again what's due as
            // its turn next comes, which takes in whatever changed during the read.
            Self::ReadOwnPullRequests => AskedAgain::Refused,
            // A sign-in's job is about its own ID, so another about the same ID would ask GitHub after the same code
            // twice.
            Self::WaitForGithubSignIn => AskedAgain::Refused,
            // A list says it's asking while its lookup runs, so nothing asks for another meanwhile. But a lookup says
            // what it found before its job ends, so a person can ask again in between, as Retry does.
            Self::LookUpModels | Self::PreflightModels => AskedAgain::RunsOnceMore,
            // The read under way may have begun before what said the changes may have changed, so it can't stand for
            // the one asked for meanwhile, which reads them from the worker the last one asked named.
            Self::ReadWorkspaceChanges | Self::CheckTitle => AskedAgain::RunsOnceMore,
            Self::FirstTitle => AskedAgain::Refused,
        }
    }
}

impl fmt::Display for JobKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::FirstTitle => "generating an initial title",
            Self::CheckTitle => "checking an automatic title",
            Self::ReadOwnPullRequests => "reading workspaces' pull requests in turn",
            Self::WaitForGithubSignIn => "waiting for a sign-in with GitHub",
            Self::LookUpModels => "asking a service which models it offers",
            Self::PreflightModels => "asking an agent CLI which models it offers",
            Self::ReadWorkspaceChanges => "reading a workspace's changes from its worker",
        })
    }
}
