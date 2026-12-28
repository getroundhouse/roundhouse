use protocol::client::ErrorCode;
use protocol::worker::AccountFor;

use super::on_a_machine::{a_turn_hearing, named, on_a_machine, the_week};
use crate::hub::stand_in_workers::{a_chat, hub_with_stand_in_workers, logged_in_as};

#[tokio::test]
async fn an_archived_workspace_cant_be_asked_its_account_so_asking_starts_no_worker() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    on_a_machine(&asked, &workspace.id, logged_in_as("ada@example.com", "Max"));
    a_turn_hearing(&hub, &asked, &chat.id, vec![the_week()]).await;
    named(&hub, &chat.id, |account| !account.limits.is_empty()).await;
    hub.workspace_archive(workspace.id.clone(), true).await.unwrap();
    let asked_before = asked.requests::<AccountFor>().len();

    let refused = hub.account_of(&workspace.id, chat.agent).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::Conflict, "{refused:?}");
    assert_eq!(asked.requests::<AccountFor>().len(), asked_before, "no worker was asked");
    assert!(hub.running_worker(&workspace.id).is_none(), "nor started");
}
