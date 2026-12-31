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
    let agent = hub.store.chat_selection(&chat.id).unwrap().agent;
    let link = hub.running_worker(&workspace.id).unwrap().id();
    hub.workspace_archive(workspace.id.clone(), true).await.unwrap();
    let asked_before = asked.requests::<AccountFor>().len();

    let refused = hub.account_of(&workspace.id, agent, link).await.unwrap_err();

    assert_eq!(refused.code, ErrorCode::Conflict, "{refused:?}");
    assert_eq!(asked.requests::<AccountFor>().len(), asked_before, "no worker was asked");
    assert!(hub.running_worker(&workspace.id).is_none(), "nor started");
}

#[tokio::test]
async fn asking_for_a_runs_account_neither_starts_a_worker_nor_asks_a_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let agent = hub.store.chat_selection(&chat.id).unwrap().agent;
    let link = hub.running_worker(&workspace.id).unwrap().id();
    let provider = hub.provider(&workspace.provider).unwrap();
    // Setup starts another worker if it loses the one it's running on.
    hub.setups_finished().await;
    hub.close_worker(&workspace, provider.as_ref()).await;
    let starts = asked.provider.workers_started();
    let lookup = || hub.account_of(&workspace.id, agent, link);

    let missing = lookup().await;
    assert_eq!(asked.provider.workers_started(), starts);
    assert_eq!(missing.unwrap(), None);
    assert!(asked.requests::<AccountFor>().is_empty());

    let _replacement = hub.ensure_worker(&workspace.id).await.unwrap();
    on_a_machine(&asked, &workspace.id, logged_in_as("grace@example.com", "Max"));
    let replaced = lookup().await;
    assert_eq!(replaced.unwrap(), None);
    assert!(asked.requests::<AccountFor>().is_empty());
}
