#![cfg(test)]

use protocol::dialing::ClientProtocol::{self, V6, V7};
use protocol::model::{SessionStatus, TitleSource};

use super::application::Local;

#[test]
fn manual_titles_print_the_selected_record_and_the_accepted_spelling() {
    let local = Local::new();
    let project = local.hub.project("aspen");
    let workspace = local.hub.workspace(&project, "elm");
    let before = local.hub.workspace_record(&workspace);
    let first = local.hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let store = local.hub.hub().store();
    let mut latest = store.get_session(&first).unwrap();
    latest.session.id = "abcd1234-latest".into();
    latest.session.created_at_ms += 1;
    latest.session.updated_at_ms += 1;
    store.insert_session(&latest, None).unwrap();

    client_dial::block_on(async {
        let endpoint = local.bind(ClientProtocol::SUPPORTED).await;
        let args = ["workspace", "rename", workspace.as_str(), "  New\n workspace\u{200b} "];
        let output = local.run(&endpoint, &args, &[V7, V6]).await;
        assert_eq!(output, "renamed elm to New workspace\n");
        let args = ["session", "rename", "elm", "  New\t chat  "];
        let output = local.run(&endpoint, &args, &[V7, V6]).await;
        assert_eq!(output, "renamed abcd1234 to New chat\n");
        endpoint.close().await;
    })
    .unwrap();

    let saved = local.hub.workspace_record(&workspace);
    assert_eq!((saved.name, saved.branch, saved.path), (before.name, before.branch, before.path));
    assert_eq!((saved.title.as_deref(), saved.title_source), (Some("New workspace"), TitleSource::ByHand));
    assert!(local.hub.session(&first).unwrap().title.is_none());
    let selected = local.hub.session(&latest.session.id).unwrap();
    assert_eq!((selected.title.as_deref(), selected.title_source), (Some("New chat"), TitleSource::ByHand));
}
