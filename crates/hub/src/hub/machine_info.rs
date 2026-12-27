use protocol::client::ApiError;
use protocol::client::machines::{
    ChooseLocalCli, LocalInstallation, MacPermissions, MachineInfo, SaveFailure, SaveResult,
};
use protocol::model::{AgentKind, CliSource, ModelListKey, WorkspaceId};

use super::{Edit, Hub};
use crate::store::Store;

impl Hub {
    /// What a client on this machine shares its computer as.
    pub(crate) async fn this_machine(&self) -> String {
        self.machine_name.read().await
    }

    pub(crate) async fn machine_info(&self) -> rrpc::Result<MachineInfo> {
        let name = self.machine_name.read().await;
        let environment = self.machine.given();
        self.blocking(move |store| {
            let mut installations = Vec::new();
            for agent in AgentKind::ALL {
                let path = environment.find_program(agent.executable()).map(|p| p.to_string_lossy().into_owned());
                installations.push(LocalInstallation { agent, source: store.cli_source(agent)?, path });
            }
            Ok(MachineInfo { hub: store.hub_id()?, name, installations, logins: store.machine_logins()? })
        })
        .await
        .map_err(|_| rrpc::Error::Internal)
    }

    pub(crate) async fn mac_permissions(&self) -> Option<MacPermissions> {
        Some(self.permission_check.as_ref()?.read().await)
    }

    pub(crate) async fn cli_source(&self, workspace: &WorkspaceId, agent: AgentKind) -> Result<CliSource, ApiError> {
        let id = workspace.clone();
        self.blocking(move |store| {
            if !store.get_workspace(&id)?.provider.is_local() {
                return Ok(CliSource::Managed);
            }
            // Goes at worker protocol 8. We send System even to workers on 6 that ignore it and run Managed.
            store.cli_source(agent)
        })
        .await
    }
}

impl Edit<'_> {
    pub(crate) async fn choose_local_cli(&self, request: ChooseLocalCli) -> rrpc::Result<SaveResult> {
        if request.agent == AgentKind::Unknown {
            return Ok(Err(SaveFailure::Invalid("Unknown agent.".into())));
        }
        if request.source == CliSource::Unknown {
            return Ok(Err(SaveFailure::Invalid("Unknown CLI source.".into())));
        }
        let observations = self.read(self.hub.holding_observations()).await?;
        self.write(move |tx| Store::choose_local_cli(tx, request)).await?;
        observations.forget_model_lists(|key| {
            matches!(key, ModelListKey::Preflight { agent, provider, .. } if *agent == request.agent && provider.is_local())
        }).await;
        Ok(Ok(()))
    }
}

#[cfg(test)]
impl Hub {
    pub(crate) async fn choose_cli_for_test(self: &std::sync::Arc<Self>, choice: ChooseLocalCli) {
        use protocol::client::machines::MachinesClient;
        let client = MachinesClient::new(self.seven_for_test("test", tokio::runtime::Handle::current()));
        client.choose_local_cli(choice).await.unwrap().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::machines::{MachinesClient, SaveWorkspaceScripts};
    use protocol::model::{AgentAccount, WorkspaceScripts};
    use protocol::worker::WorkerRequest;

    use super::*;
    use crate::hub::stand_in_workers::{TIMEOUT, a_chat, a_turn, hub_with_stand_in_workers};
    use crate::hub::tests::hub_in;

    #[tokio::test]
    async fn workspace_scripts_save_together_and_both_see_the_values_previewed_for_local() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let project = hub.store.get_project(&"r".into()).unwrap();
        let scripts = WorkspaceScripts { setup: "make setup".into(), archive: "make clean".into() };
        let save =
            SaveWorkspaceScripts { project: project.id.clone(), expected: project.rev, scripts: scripts.clone() };
        let client = MachinesClient::new(hub.seven_for_test("test", tokio::runtime::Handle::current()));
        client.save_workspace_scripts(save.clone()).await.unwrap().unwrap();
        let after = hub.store.get_project(&project.id).unwrap();
        assert!(after.rev > project.rev);
        assert_eq!(after.machines, project.machines);
        assert_eq!(after.images, project.images);
        assert!(matches!(client.save_workspace_scripts(save.clone()).await.unwrap(), Err(SaveFailure::Conflict(_))));
        let info = hub.machine_info().await.unwrap();
        let workspace = hub.workspace_create("r".into(), None, None, None).await.unwrap();
        waiting::task::until(TIMEOUT, "setup to finish", || hub.setup_gates.lock().is_empty()).await;
        hub.workspace_archive(workspace.id, false).await.unwrap();
        let setup = asked.requests(|request| {
            let WorkerRequest::SetupWorkspace(s) = request else { return None };
            Some(s.clone())
        });
        let archive = asked.requests(|request| {
            let WorkerRequest::ArchiveScript(s) = request else { return None };
            Some(s.clone())
        });
        assert_eq!(setup[0].script.as_ref(), Some(&scripts.setup));
        assert_eq!(archive[0].script.as_ref(), Some(&scripts.archive));
        for env in [&setup[0].env, &archive[0].env] {
            let vars: std::collections::HashMap<_, _> =
                env.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
            assert_eq!(vars["ROUNDHOUSE_PROJECT_ID"], "r");
            assert_eq!(vars["ROUNDHOUSE_PROJECT_NAME"], "repo");
            assert_eq!(vars["ROUNDHOUSE_HUB_ID"], info.hub.as_str());
            assert_eq!(vars["ROUNDHOUSE_HUB_NAME"], info.name);
            assert_eq!(vars["ROUNDHOUSE_PROVIDER_ID"], "local");
            assert_eq!(vars["ROUNDHOUSE_PROVIDER_NAME"], "Local");
            assert_eq!(vars["ROUNDHOUSE_PROVIDER_TYPE"], "local");
        }
        let mut invalid = save;
        invalid.expected = after.rev;
        invalid.scripts.archive = "a".repeat(65537);
        assert!(matches!(client.save_workspace_scripts(invalid).await.unwrap(), Err(SaveFailure::Invalid(_))));
    }

    #[tokio::test]
    async fn local_cli_changes_only_the_next_launch_for_the_chosen_agent() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let agent = AgentKind::Claude;
        let client = MachinesClient::new(hub.seven_for_test("test", tokio::runtime::Handle::current()));
        for source in [CliSource::Managed, CliSource::System, CliSource::Managed] {
            hub.choose_cli_for_test(ChooseLocalCli { agent, source }).await;
            let info = client.info().await.unwrap();
            assert_eq!(info.installations.iter().find(|i| i.agent == agent).unwrap().source, source);
            for invalid in [
                ChooseLocalCli { agent, source: CliSource::Unknown },
                ChooseLocalCli { agent: AgentKind::Unknown, source },
            ] {
                assert!(matches!(client.choose_local_cli(invalid).await.unwrap(), Err(SaveFailure::Invalid(_))));
            }
            assert_eq!(client.info().await.unwrap(), info);
            let (workspace, chat) = a_chat(&hub).await;
            let spec = a_turn(&hub, &asked, &chat.id, protocol::prompt::Prompt::new("hi"), None).await;
            assert_eq!(spec.cli_source, source);
            assert!(hub.cli_source(&workspace.id, AgentKind::Codex).await.unwrap().is_managed());
        }
    }

    #[tokio::test]
    async fn a_machine_login_can_be_reported_without_an_email_and_a_late_report_cannot_replace_it() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let identity = AgentAccount { logged_in: true, login: Some("API key".into()), ..Default::default() };
        hub.launched_under(&"s".into(), identity.clone(), 20).await.unwrap();
        hub.launched_under(&"s".into(), AgentAccount::default(), 10).await.unwrap();
        let info = hub.machine_info().await.unwrap();
        assert_eq!(info.logins.len(), 1);
        assert_eq!(info.logins[0].identity, identity);
        assert_eq!(info.logins[0].read_at_ms, 20);
        hub.launched_under(&"s".into(), AgentAccount::default(), 30).await.unwrap();
        assert!(hub.machine_info().await.unwrap().logins.is_empty());
    }
}
