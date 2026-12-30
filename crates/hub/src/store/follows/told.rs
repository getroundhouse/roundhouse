//! The hub keeps `follows.told` across restarts so it reports a problem again only if it clears and returns.

use protocol::model::{BranchName, CommitId, PullRequestNumber};
use serde::{Deserialize, Serialize};

/// Empty for a follow told by its task, which tells nothing this way.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    #[serde(default, skip_serializing_if = "none_yet")]
    pub count: u32,
    /// The chat follow to identify in a workspace start's news after its pending prompt is gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_follow_id: Option<protocol::model::FollowId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pull_requests: Vec<ToldOf>,
}

impl Told {
    pub fn of(&self, number: PullRequestNumber) -> Option<&ToldOf> {
        self.pull_requests.iter().find(|told| told.number == number)
    }

    /// Kept from now on, if it wasn't.
    pub fn of_mut(&mut self, number: PullRequestNumber) -> &mut ToldOf {
        if let Some(at) = self.pull_requests.iter().position(|told| told.number == number) {
            return &mut self.pull_requests[at];
        }
        self.pull_requests.push(ToldOf { number, placed: None, problems: Vec::new() });
        let last = self.pull_requests.len() - 1;
        &mut self.pull_requests[last]
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ToldOf {
    pub number: PullRequestNumber,
    /// Where it was in its stack as last told, which a change is judged against. `None` until its stack is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed: Option<StackPlace>,
    /// One per kind while it stands, except early warnings, which are kept per revision.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<ToldProblem>,
}

impl ToldOf {
    pub fn previous(&self, problem: &ToldProblem) -> Option<&ToldProblem> {
        self.problems.iter().find(|told| told.same_key(problem))
    }

    pub fn keep(&mut self, problem: ToldProblem) {
        self.problems.retain(|told| !told.same_key(&problem));
        self.problems.push(problem);
    }
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde's skip_serializing_if passes a reference")]
fn none_yet(count: &u32) -> bool {
    *count == 0
}

/// Of a pull request in its stack.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StackPlace {
    pub destination: BranchName,
    /// Those under it that haven't merged.
    pub dependencies: Vec<PullRequestNumber>,
}

/// Each keyed so the same problem is told once, and a new one of its kind is told again: by the commit it's on, by
/// GitHub's time for one GitHub dates, or by its lasting for one it says only while it lasts.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "problem", rename_all = "snake_case")]
pub enum ToldProblem {
    /// One member closed while its follow kept waiting for another.
    Closed,
    /// A rerun on the same revision can clear a failure, but gets no second early warning.
    EarlyCheckFailure {
        revision: CommitId,
    },
    /// The revision its checks ran on, so a failure after a push is new.
    ChecksFailed {
        revision: CommitId,
    },
    Conflicts {
        head: CommitId,
    },
    NeedsRebase {
        head: CommitId,
    },
    ChangesRequested {
        at_ms: i64,
    },
    LeftQueue {
        at_ms: i64,
    },
    /// The merge queue says it can't merge it, which it says while it holds it.
    Unmergeable,
    Draft,
    /// It couldn't be read.
    Unavailable,
    /// One a newer hub told.
    #[serde(other)]
    Unknown,
}

impl ToldProblem {
    pub fn same_key(&self, other: &ToldProblem) -> bool {
        // A force push can bring back an earlier revision. Only its own warning counts as already told.
        match (self, other) {
            (Self::EarlyCheckFailure { revision: a }, Self::EarlyCheckFailure { revision: b }) => a == b,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pull_request_keeps_one_problem_of_each_kind_and_an_unknown_one_reads() {
        let mut told = Told::default();
        let seven = PullRequestNumber::try_from(7).unwrap();
        told.of_mut(seven).keep(ToldProblem::ChecksFailed { revision: "a".into() });
        told.of_mut(seven).keep(ToldProblem::Draft);
        told.of_mut(seven).keep(ToldProblem::ChecksFailed { revision: "b".into() });

        let kept = &told.of(seven).unwrap().problems;
        assert_eq!(kept, &[ToldProblem::Draft, ToldProblem::ChecksFailed { revision: "b".into() }]);
        let newer: ToldProblem = serde_json::from_str(r#"{"problem":"reverted","by":"a"}"#).unwrap();
        assert_eq!(newer, ToldProblem::Unknown);
    }

    /// As the `told` column keeps it: each problem told, keyed as it is, and where each pull request was in its stack.
    /// One a newer hub told still reads.
    #[test]
    fn what_a_follow_has_told_keeps_its_form() {
        let (six, seven) = (PullRequestNumber::try_from(6).unwrap(), PullRequestNumber::try_from(7).unwrap());
        let problems = vec![
            ToldProblem::Closed,
            ToldProblem::EarlyCheckFailure { revision: "c0".into() },
            ToldProblem::ChecksFailed { revision: "c1".into() },
            ToldProblem::Conflicts { head: "h1".into() },
            ToldProblem::NeedsRebase { head: "h1".into() },
            ToldProblem::ChangesRequested { at_ms: 5 },
            ToldProblem::LeftQueue { at_ms: 6 },
            ToldProblem::Unmergeable,
            ToldProblem::Draft,
            ToldProblem::Unavailable,
        ];
        let placed = StackPlace { destination: "main".into(), dependencies: vec![six] };
        let told = Told {
            count: 3,
            chat_follow_id: None,
            pull_requests: vec![
                ToldOf { number: six, placed: None, problems: Vec::new() },
                ToldOf { number: seven, placed: Some(placed), problems },
            ],
        };
        let written = concat!(
            r#"{"count":3,"pull_requests":[{"number":6},{"number":7,"placed":{"destination":"main","dependencies":[6]},"#,
            r#""problems":[{"problem":"closed"},{"problem":"early_check_failure","revision":"c0"},"#,
            r#"{"problem":"checks_failed","revision":"c1"},{"problem":"conflicts","head":"h1"},"#,
            r#"{"problem":"needs_rebase","head":"h1"},{"problem":"changes_requested","at_ms":5},"#,
            r#"{"problem":"left_queue","at_ms":6},{"problem":"unmergeable"},{"problem":"draft"},"#,
            r#"{"problem":"unavailable"}]}]}"#,
        );

        assert_eq!(serde_json::to_string(&told).unwrap(), written);
        assert_eq!(serde_json::from_str::<Told>(written).unwrap(), told);
        assert_eq!(serde_json::to_string(&Told::default()).unwrap(), "{}");
        let newer: Told = serde_json::from_str(
            r#"{"count":1,"pull_requests":[{"number":7,"problems":[{"problem":"reverted","by":"a"}]}],"since":2}"#,
        )
        .unwrap();
        assert_eq!(newer.of(seven).unwrap().problems, [ToldProblem::Unknown]);
    }
}
