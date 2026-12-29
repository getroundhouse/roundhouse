use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Asks, Request};
use crate::capability::calls::Call;
use crate::model::{ApprovalId, AwsRole, ProviderName};
use crate::worker::{CONFIGURE_HUB, CONFIGURE_PROJECT, TOOLS_SERVER};

/// A change to Roundhouse's settings that an agent asked for, with all its card says except the agent's reason. Chats
/// keep these, so one made by any build has to stay readable.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "setting", rename_all = "snake_case")]
pub enum SettingsChange {
    Image {
        project: String,
        /// As a person knows it.
        provider: String,
        provider_id: ProviderName,
        /// Whether new workspaces have an image to use until the next is built.
        current: bool,
        before: String,
        after: String,
    },
    Aws {
        /// Only for apps that can't show the card without it.
        hub: String,
        project: String,
        before: Option<AwsRole>,
        after: AwsRole,
    },
    /// Turns it on.
    PublicAddress { hub: String },
}

impl SettingsChange {
    pub fn asked(&self, why: String) -> Request {
        let tool = match self {
            Self::Image { .. } | Self::Aws { .. } => CONFIGURE_PROJECT,
            Self::PublicAddress { .. } => CONFIGURE_HUB,
        };
        let mut input = serde_json::to_value(self).unwrap_or_default();
        input["effect"] = self.effect().into();
        let call = Call::Mcp { server: TOOLS_SERVER.into(), tool: tool.into(), input };
        Request { asks: Asks::Call { call }, suggested: Vec::new(), always: true, why: Some(why) }
    }

    /// An app from before a setting could be asked for shows the person the request as it is, so it has to say this.
    fn effect(&self) -> &'static str {
        match self {
            Self::Image { .. } => "Saves this image script and rebuilds the image.",
            Self::Aws { .. } => "Lets every agent in the project use this AWS role.",
            Self::PublicAddress { .. } => {
                "Turns on a public HTTPS address for this hub. Public certificate logs list the address for good."
            }
        }
    }

    /// `None` for any other request, or for a setting this build doesn't know.
    pub fn read(id: &ApprovalId, request: &Request) -> Option<Self> {
        let Asks::Call { call: Call::Mcp { input, .. } } = &request.asks else { return None };
        let mut input = input.as_object().filter(|_| id.is_settings_change())?.clone();
        // While `update_project` was the only one of these tools, a request didn't say which setting it was for.
        input.entry("setting").or_insert_with(|| "image".into());
        serde_json::from_value(Value::Object(input)).ok()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_change_reads_back_as_it_was_asked_for_and_only_from_the_hubs_own_request() {
        let role = |name: &str| crate::fixtures::aws_role(name);
        let (hub, project) = ("Studio".to_owned(), "site".to_owned());
        let image = SettingsChange::Image {
            project: project.clone(),
            provider: "Linux sandbox".into(),
            provider_id: "microsandbox".into(),
            current: true,
            before: String::new(),
            after: "echo ready".into(),
        };
        for (change, tool) in [
            (image, "configure_project"),
            (SettingsChange::PublicAddress { hub: hub.clone() }, "configure_hub"),
            (
                SettingsChange::Aws { hub, project, before: Some(role("Read")), after: role("Deploy") },
                "configure_project",
            ),
        ] {
            let request = change.asked("AWS reads it.".into());

            let Asks::Call { call: Call::Mcp { server, tool: called, input } } = &request.asks else {
                panic!("{request:?}")
            };
            assert_eq!((server.as_str(), called.as_str()), ("roundhouse", tool));
            assert!(request.always);
            assert_eq!(input["effect"], change.effect());
            assert_eq!(SettingsChange::read(&ApprovalId::for_settings_change("1"), &request), Some(change));
            assert_eq!(SettingsChange::read(&"an-agents".into(), &request), None);
        }
    }

    #[test]
    fn a_request_from_before_there_were_other_settings_is_for_the_image() {
        let input = json!({
            "hub": "Studio", "current": true, "project": "site", "provider": "Linux sandbox",
            "provider_id": "microsandbox", "before": "", "after": "echo ready",
        });
        let call = Call::Mcp { server: "roundhouse".into(), tool: "update_project".into(), input };
        let request = Request { asks: Asks::Call { call }, suggested: Vec::new(), always: true, why: None };

        let read = SettingsChange::read(&"project-change-1".into(), &request);

        let Some(SettingsChange::Image { provider_id, after, .. }) = read else { panic!("{read:?}") };
        assert_eq!((provider_id.as_str(), after.as_str()), ("microsandbox", "echo ready"));
    }
}
