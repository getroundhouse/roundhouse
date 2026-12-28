//! No runtime, worker or store participates in these decisions.

use protocol::model::{SetupStatus, WorkspaceStatus};

use super::*;

fn ready() -> View {
    View { status: WorkspaceStatus::Ready, setup: SetupStatus::Succeeded, progress: Progress::default() }
}

impl View {
    fn apply(self, input: Input) -> Self {
        self.decide(input, Chats::default()).unwrap().0
    }

    fn report(self, evidence: Evidence) -> Self {
        self.apply(Input::Observed(self.action().unwrap(), evidence))
    }
}

#[test]
fn a_warning_ends_one_claim_and_a_late_answer_cannot_change_the_next() {
    let checking = ready().apply(Input::Archive);
    let old = checking.action().unwrap();
    let risk = Input::Observed(old, Evidence::Inspected { files_at_risk: true });
    let (back, warning) = checking.decide(risk, Chats::default()).unwrap();
    assert!(warning.unwrap().files);
    assert_eq!(back.status, WorkspaceStatus::Ready);
    let next = back.apply(Input::Archive);
    assert_ne!(old, next.action().unwrap());
    for stale in [risk, Input::ArchiveAnyway, Input::Restore, Input::StartSetup] {
        assert!(next.decide(stale, Chats::default()).is_none());
    }
    assert_eq!(next.report(Evidence::Blocked).status, WorkspaceStatus::Ready, "nothing was closed");
    let closing = next.report(Evidence::Inspected { files_at_risk: false });
    let delayed = Input::Observed(next.action().unwrap(), Evidence::Blocked);
    assert!(closing.decide(delayed, Chats::default()).is_none());
}

#[test]
fn skipping_setup_never_reads_as_success_and_never_reaches_a_later_attempt() {
    let first = ready().apply(Input::StartSetup);
    let shown = first.setup_attempt().unwrap();
    let skipping = first.apply(Input::SkipSetup(shown));
    assert_eq!((skipping.setup, skipping.skipping_setup()), (SetupStatus::Running, true), "until the worker says");
    let skipped = skipping.apply(Input::SetupEnded(shown, Some(0)));
    assert_eq!(skipped.setup, SetupStatus::Failed { code: None });

    let next = skipped.apply(Input::StartSetup);
    assert!(next.decide(Input::SkipSetup(shown), Chats::default()).is_none());
    let done = next.apply(Input::SetupEnded(next.setup_attempt().unwrap(), Some(0)));
    assert_eq!(done.setup, SetupStatus::Succeeded);
}

#[test]
fn only_confirmation_can_pass_a_failed_script_and_removal_always_needs_verification() {
    for confirmed in [false, true] {
        let checking = if confirmed {
            ready().apply(Input::ArchiveAnyway)
        } else {
            ready().apply(Input::Archive).report(Evidence::Inspected { files_at_risk: false })
        };
        let script = checking.report(Evidence::AdmissionClosed).report(Evidence::Drained);
        let next = script.report(Evidence::ScriptEnded { succeeded: false });
        let early = Input::Observed(next.action().unwrap(), Evidence::RemovalConfirmed);
        assert!(next.decide(early, Chats::default()).is_none());
        if confirmed {
            let removing = next.report(Evidence::Verified);
            assert_eq!(removing.report(Evidence::RemovalConfirmed).status, WorkspaceStatus::Archived);
            assert_eq!(removing.report(Evidence::Blocked).report(Evidence::Usable).status, WorkspaceStatus::Ready);
        } else {
            assert_eq!(next.report(Evidence::Usable).status, WorkspaceStatus::Ready);
        }
    }
}
