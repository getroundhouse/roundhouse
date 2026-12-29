use protocol::client::machines::{ChooseLocalCli, MachineInfo, Machines, SaveResult, SaveWorkspaceScripts};
use protocol::client::system_permissions::{MacOsPermissions, SystemPermissions};
use rrpc::{Context, HandlerResult};

use super::rpc::Service;
use crate::hub::Edit;

impl Machines for Service {
    async fn info(&self, cx: Context) -> HandlerResult<MachineInfo> {
        cx.reply(self.read_until(cx.deadline(), self.hub.machine_info()).await??)
    }

    async fn permissions(&self, cx: Context) -> HandlerResult<Option<MacOsPermissions>> {
        let found = self.read_until(cx.deadline(), self.hub.system_permissions.refresh()).await?;
        cx.reply(match found {
            Some(SystemPermissions::MacOs(permissions)) => Some(permissions),
            Some(SystemPermissions::Unknown) | None => None,
        })
    }

    async fn choose_local_cli(&self, cx: Context, choice: ChooseLocalCli) -> HandlerResult<SaveResult> {
        let edit = Edit::new(&self.hub, &self.access, cx.deadline())?;
        cx.reply(edit.choose_local_cli(choice).await?)
    }

    async fn save_workspace_scripts(&self, cx: Context, save: SaveWorkspaceScripts) -> HandlerResult<SaveResult> {
        let edit = Edit::new(&self.hub, &self.access, cx.deadline())?;
        cx.reply(edit.save_workspace_scripts(save).await?)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use protocol::client::v7::ClientToHub;
    use protocol::model::{AgentKind, CliSource, Rev, WorkspaceScripts};
    use rrpc::Error;
    use telemetry_sdk::testing::Logs;

    use super::*;
    use crate::hub::tests::hub_in;
    use crate::server::tests::{WAIT, hold_writer, revocable_service};

    #[tokio::test]
    async fn a_failed_refresh_is_separate_from_a_successful_save() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, _registration) = revocable_service(hub.clone(), &client);
        let method = ClientToHub::spec().method("Machines.choose_local_cli").unwrap();
        let cx = Context::incoming(method, Instant::now() + WAIT, None, false).unwrap();
        let choice = ChooseLocalCli { agent: AgentKind::Claude, source: CliSource::System };
        assert_eq!(hub.store().cli_source(choice.agent).unwrap(), CliSource::Managed);
        hub.store().holding_writes().execute_batch("DROP TABLE machine_agent_logins").unwrap();

        let logs = Logs::capture();
        service.choose_local_cli(cx, choice).await.unwrap().into_reply().unwrap().unwrap();
        let info = ClientToHub::spec().method("Machines.info").unwrap();
        let cx = Context::incoming(info, Instant::now() + WAIT, None, false).unwrap();
        assert!(matches!(service.info(cx).await, Err(Error::Internal)));
        assert_eq!(hub.store().cli_source(choice.agent).unwrap(), CliSource::System);
        assert_eq!(logs.events().iter().filter(|event| event["event"] == "database.failed").count(), 1);
    }

    #[tokio::test]
    async fn settings_edits_need_time_and_the_original_device_registration_at_the_writer() {
        let dir = tempfile::tempdir().unwrap();
        let hub = hub_in(dir.path());
        let client = hub.updates.clients.connection();
        let (service, revoke) = revocable_service(hub.clone(), &client);
        let before = hub.machine_info().await.unwrap();
        let context = |name, deadline| {
            let method = ClientToHub::spec().method(name).unwrap();
            Context::incoming(method, deadline, None, false).unwrap()
        };
        let expired = context("Machines.save_workspace_scripts", Instant::now());
        let save = SaveWorkspaceScripts {
            project: "absent".into(),
            expected: Rev::default(),
            scripts: WorkspaceScripts::default(),
        };
        assert!(matches!(service.save_workspace_scripts(expired, save).await, Err(Error::Timeout)));

        let deadline = Instant::now() + WAIT;
        let change = ChooseLocalCli { agent: AgentKind::Claude, source: CliSource::System };
        let (release, writer) = hold_writer(&hub).await;
        let mut saving =
            std::pin::pin!(service.choose_local_cli(context("Machines.choose_local_cli", deadline), change));
        assert!(saving.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());

        revoke.send_replace(true);
        release.send(()).unwrap();
        writer.await.unwrap();

        assert!(matches!(saving.await, Err(Error::Unauthorized)));
        assert!(matches!(service.info(context("Machines.info", deadline)).await, Err(Error::Unauthorized)));
        assert_eq!(hub.machine_info().await.unwrap(), before);
    }
}
