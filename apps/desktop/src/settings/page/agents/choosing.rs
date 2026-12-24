use gpui_kit::Context;
use protocol::client::accounts::AgentAccountsClient;
pub(super) use protocol::client::accounts::Choice;
use protocol::model::AgentKind;

use super::kept::Kept;

impl Kept {
    pub(super) fn choose_default(&mut self, agent: AgentKind, choice: Choice, cx: &mut Context<Self>) {
        let Some(asking) = &self.asking else { return };
        self.choosing.start(
            "change the default",
            asking.hub.client::<AgentAccountsClient>().set_default(agent, choice),
            cx,
        );
    }
}
