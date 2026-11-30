use protocol::capability::output::{Todo, TodoList, TodoStatus};

use super::steps::{StepTone, StepsTrayState, steps_summary};

fn todo(text: &str, status: TodoStatus, doing: Option<&str>) -> Todo {
    Todo { id: None, text: text.into(), status, doing: doing.map(Into::into), priority: None, after: Vec::new() }
}

#[test]
fn empty_list_has_no_summary_and_isn_t_finished() {
    let empty = TodoList { items: Vec::new(), note: Some("Ignored".into()) };
    assert!(!empty.is_finished());
    assert_eq!(steps_summary(&empty), None);
}

#[test]
fn summary_picks_active_step_doing_and_excludes_cancelled_from_total() {
    let list = TodoList {
        items: vec![
            todo("First", TodoStatus::Done, None),
            todo("Second", TodoStatus::Done, None),
            todo("Run tests", TodoStatus::InProgress, Some("Running workspace tests")),
            todo("Update docs", TodoStatus::Pending, None),
            todo("Legacy fallback", TodoStatus::Cancelled, None),
        ],
        note: None,
    };

    let summary = steps_summary(&list).unwrap();
    assert_eq!(summary.tone, StepTone::InProgress);
    assert_eq!(summary.headline, "Running workspace tests");
    assert_eq!(summary.count.as_deref(), Some("2 / 4"));
}

#[test]
fn summary_falls_back_to_first_pending_step_when_none_is_in_progress() {
    let list = TodoList {
        items: vec![todo("First", TodoStatus::Done, None), todo("Second step", TodoStatus::Pending, None)],
        note: None,
    };

    let summary = steps_summary(&list).unwrap();
    assert_eq!(summary.tone, StepTone::Pending);
    assert_eq!(summary.headline, "Second step");
    assert_eq!(summary.count.as_deref(), Some("1 / 2"));
}

#[test]
fn finished_summary_handles_plural_singular_and_all_skipped() {
    let many = TodoList {
        items: vec![
            todo("One", TodoStatus::Done, None),
            todo("Two", TodoStatus::Done, None),
            todo("Three", TodoStatus::Cancelled, None),
        ],
        note: None,
    };
    let summary = steps_summary(&many).unwrap();
    assert_eq!(summary.tone, StepTone::Finished);
    assert_eq!(summary.headline, "All 2 steps done");
    assert_eq!(summary.count.as_deref(), Some("2 / 2"));

    let one = TodoList { items: vec![todo("Only", TodoStatus::Done, None)], note: None };
    let summary = steps_summary(&one).unwrap();
    assert_eq!(summary.tone, StepTone::Finished);
    assert_eq!(summary.headline, "1 step done");
    assert_eq!(summary.count.as_deref(), Some("1 / 1"));

    let skipped = TodoList { items: vec![todo("Dropped", TodoStatus::Cancelled, None)], note: None };
    let summary = steps_summary(&skipped).unwrap();
    assert_eq!(summary.tone, StepTone::Finished);
    assert_eq!(summary.headline, "All steps skipped");
    assert_eq!(summary.count, None);
}

#[test]
fn tray_state_collapses_once_when_finished_and_keeps_user_reopen_even_without_prior_sync() {
    let active = TodoList { items: vec![todo("Work", TodoStatus::InProgress, None)], note: None };
    let done = TodoList { items: vec![todo("Work", TodoStatus::Done, None)], note: None };

    let mut state = StepsTrayState::default();
    assert!(!state.is_open());

    state.sync(Some(&active));
    state.toggle(Some(&active));
    assert!(state.is_open());

    // Transition to finished collapses the tray automatically.
    assert!(state.sync(Some(&done)));
    assert!(!state.is_open());

    // Re-opening a finished tray stays open across further identical syncs.
    state.toggle(Some(&done));
    assert!(state.is_open());
    assert!(!state.sync(Some(&done)));
    assert!(state.is_open());

    // Toggling a fresh (unsynced) state on an already-finished list also survives a subsequent sync.
    let mut fresh = StepsTrayState::default();
    fresh.toggle(Some(&done));
    assert!(fresh.is_open());
    assert!(!fresh.sync(Some(&done)));
    assert!(fresh.is_open());

    // Clearing the list resets everything back to default.
    assert!(state.sync(None));
    assert!(!state.is_open());
}
