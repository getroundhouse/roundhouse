use std::time::{Duration, Instant};

use protocol::dialing::TicketSecret;
use protocol::model::{InstanceId, Rev, SessionId, WorkspaceId};
use protocol::worker::ToolsToken;

use crate::store::WorkerAdmission;
use crate::store::tests::store_with_session;

#[test]
fn a_workspace_keeps_the_port_its_tools_were_last_served_on_without_changing_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = WorkspaceId::from("w");
    let rev = store.get_workspace(&id).unwrap().rev;

    assert_eq!(store.tools_port(&id).unwrap(), None);
    store.set_tools_port(&id, 50_001).unwrap();
    store.set_tools_port(&id, 50_002).unwrap();

    assert_eq!(store.tools_port(&id).unwrap(), Some(50_002));
    assert_eq!(store.get_workspace(&id).unwrap().rev, rev);
    assert_ne!(rev, Rev::default());
}

#[test]
fn a_session_keeps_the_first_token_made_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let id = SessionId::from("s");

    let first = store.tools_token(&id, &ToolsToken::new("first")).unwrap();
    let again = store.tools_token(&id, &ToolsToken::new("second")).unwrap();

    assert_eq!(first, ToolsToken::new("first"));
    assert_eq!(again, first);
}

#[test]
fn a_session_without_a_record_gets_no_token() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());

    assert!(store.tools_token(&SessionId::from("nobody"), &ToolsToken::new("t")).is_err());
}

#[test]
fn recording_the_port_and_token_needs_an_open_chat_a_current_link_and_time_left() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let (instance, workspace, chat) = (InstanceId::from("w"), WorkspaceId::from("w"), SessionId::from("s"));
    let secret = TicketSecret::from("once".to_owned());
    let deadline = Instant::now() + Duration::from_secs(5);
    assert!(store.instance_ticket(&instance, &secret).unwrap());
    let admitted = store.admit_worker(&secret, "key", deadline).unwrap();
    assert!(matches!(admitted, WorkerAdmission::Admitted(id) if id == instance));

    let record = |until, current| {
        let made = ToolsToken::new("proposed");
        store
            .record_tools_if((&instance, "key"), &chat, 50_002, &made, until, |id| current && *id == workspace)
            .unwrap()
    };
    assert_eq!(record(deadline, true), None, "the worker hasn't reported a worktree yet");
    let mut ready = store.get_workspace(&workspace).unwrap();
    ready.path = Some(dir.path().display().to_string());
    store.seed_update_workspace(&ready).unwrap();
    store.set_session_closed(&chat, Some(1)).unwrap();
    assert_eq!(record(deadline, true), None);
    store.set_session_closed(&chat, None).unwrap();
    assert_eq!(record(deadline, false), None);
    assert_eq!(record(Instant::now(), true), None);
    assert_eq!(store.tools_port(&workspace).unwrap(), None);
    let first = ToolsToken::new("first");
    assert_eq!(store.tools_token(&chat, &first).unwrap(), first);
    assert_eq!(record(deadline, true), Some(first));
    assert_eq!(store.tools_port(&workspace).unwrap(), Some(50_002));
}
