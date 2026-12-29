use protocol::capability::approvals::SettingsChange;
use protocol::capability::calls::Call;
use protocol::event::{About, EventBody};
use protocol::model::{ApprovalId, AwsRole, Seq, SessionStatus};
use serde_json::json;
use test_hub::TestHub;
use test_hub::events::{command, first_turn, said, text, typed_call, user_prompt};

use super::credentials_screens::role;
use super::frame::CHAT;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::sidebar;

const SELECT: &[Step] = &[Step::Select(FOCUS)];

pub(super) const SCREENS: &[Screen] = &[
    Screen { name: "approval-public-address", hub: Some(address), frame: CHAT, steps: SELECT },
    Screen { name: "approval-aws-role", hub: Some(first_role), frame: CHAT, steps: SELECT },
    Screen { name: "approval-aws-role-instead", hub: Some(another_role), frame: CHAT, steps: SELECT },
    Screen { name: "approval-image-script", hub: Some(image), frame: CHAT, steps: SELECT },
];

const HUB: &str = "Mac Studio";

fn asking(before: Vec<EventBody>, tool: &str, change: &SettingsChange, why: &str) -> TestHub {
    let mut events = before;
    let call = Call::Mcp { server: "roundhouse".into(), tool: tool.into(), input: json!({ "reason": why }) };
    events.push(typed_call("msg-9", "mcp-9", call));
    let hub = TestHub::new();
    let chat = hub.chat(&sidebar(&hub), SessionStatus::WaitingApproval, events);
    // Once the chat is there, since a hub that finds one from before it started cancels it.
    if let Some(mut last) = hub.events_from(&chat, Seq::FIRST).pop() {
        let request = EventBody::ApprovalRequested {
            approval_id: ApprovalId::for_settings_change("1"),
            request: Box::new(change.asked(why.into())),
            about: About::Itself,
            asked_by: None,
        };
        hub.following().send_after(&mut last, request);
    }
    hub
}

fn setting_up() -> Vec<EventBody> {
    let asked = "Set up AWS access for this project. Agents need read access to CloudWatch logs and the staging S3 \
                 buckets.";
    let first = "AWS reads this hub’s keys from its public address, which is off. I’ll ask for that first.";
    first_turn(user_prompt(asked), [text("msg-1", first)])
}

fn address() -> TestHub {
    let change = SettingsChange::PublicAddress { hub: HUB.into() };
    let why = "AWS reads the hub’s keys there. It has to be on before I create the identity provider.";
    asking(setting_up(), "configure_hub", &change, why)
}

fn role_from(before: Option<AwsRole>) -> TestHub {
    let mut events = setting_up();
    events.push(command("msg-2", "toolu-2", "terraform apply", Some("Create the identity provider and role")));
    events.push(said("toolu-2", "Apply complete! Resources: 3 added, 0 changed, 0 destroyed."));
    let change =
        SettingsChange::Aws { hub: HUB.into(), project: "roundhouse".into(), before, after: role("roundhouse-agents") };
    let why = "It’s the role I added in infra/agents.tf. It can read CloudWatch logs and the staging S3 buckets.";
    asking(events, "configure_project", &change, why)
}

fn first_role() -> TestHub {
    role_from(None)
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
fn another_role() -> TestHub {
    let region = "us-east-1".to_owned().try_into().unwrap();
    role_from(Some(AwsRole { region, ..role("roundhouse-staging") }))
}

fn image() -> TestHub {
    let change = SettingsChange::Image {
        project: "roundhouse".into(),
        provider: "Linux sandbox".into(),
        provider_id: "microsandbox".into(),
        current: true,
        before: "set -e\n(cd roundhouse && cargo build --locked)\n".into(),
        after: "set -e\nsudo apt-get install --yes protobuf-compiler\n(cd roundhouse && cargo build --locked)\n".into(),
    };
    let asked = user_prompt("Find out why the rebuild failed and suggest a fix.");
    let events = first_turn(asked, [text("msg-1", "The signals build needs protoc, which the image doesn’t have.")]);
    asking(events, "configure_project", &change, "The signals build needs protoc. This installs it before the builds.")
}
