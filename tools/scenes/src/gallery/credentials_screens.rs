use gpui_kit::px;
use protocol::client::aws::RoleTest;
use protocol::client::roundhouse_link::{PublicAddressStanding, TurningOnStep};
use protocol::model::AwsRole;
use test_hub::{HubBuild, TestHub};

use super::frame::Frame;
use super::link_screens::HOSTNAME;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::scenarios::conversation_on;
use super::worlds::{providers_project_account, running_with_accounts};

const PROJECT: Step = Step::Click("settings-page-project-repo-1");
const CREDENTIALS: Step = Step::Click("project-credentials");
const AWS: Step = Step::Click("credentials-aws");
const MANUAL_SETUP: Step = Step::Click("aws-manual-setup");
const ROLE: &str = "arn:aws:iam::111122223333:role/roundhouse-agents";

const fn page(name: &'static str, hub: fn() -> TestHub, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(hub), frame: Frame::Layout, steps }
}

const fn open(shows: &'static str) -> [Step; 7] {
    [Step::ClientSeven, Step::Select(FOCUS), Step::OpenSettings, PROJECT, CREDENTIALS, AWS, Step::WaitFor(shows)]
}

const fn by_hand(shows: &'static str) -> [Step; 8] {
    let [first, select, settings, project, credentials, aws, _] = open(shows);
    [first, select, settings, project, credentials, aws, MANUAL_SETUP, Step::WaitFor(shows)]
}

pub(super) const SCREENS: &[Screen] = &[
    page(
        "settings-project-credentials",
        running_with_accounts,
        &[Step::Select(FOCUS), Step::OpenSettings, PROJECT, CREDENTIALS],
    ),
    page("settings-project-aws", works, &open("aws-status")),
    page("settings-project-aws-none", || on(no_role()), &open("aws-manual-setup")),
    page("settings-project-aws-manual", || on(no_role()), &by_hand("copy-policy")),
    page("settings-project-aws-manual-off", no_role, &by_hand("turn-on-address")),
    page(
        "settings-project-aws-typed",
        || on(no_role()),
        &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            CREDENTIALS,
            AWS,
            Step::Click("aws-role"),
            Step::Type(ROLE),
            Step::Click("aws-region"),
            Step::Type("us-west-2"),
        ],
    ),
    page(
        "settings-project-aws-not-saved",
        || on(no_role()),
        &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            CREDENTIALS,
            AWS,
            Step::Click("aws-role"),
            Step::Type(ROLE),
            Step::Click("aws-region"),
            Step::Type("Oregon"),
            Step::Click("save-aws-role"),
        ],
    ),
    page("settings-project-aws-testing", testing, &open("aws-status")),
    page("settings-project-aws-refused", refused, &open("aws-refused")),
    page(
        "settings-project-aws-smallest",
        refused,
        &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            PROJECT,
            CREDENTIALS,
            AWS,
            Step::WindowWidth(px(480.0)),
            Step::WaitFor("aws-refused"),
        ],
    ),
    page("settings-project-aws-address-off", || with_role(no_role()), &open("aws-address-off")),
    page("settings-project-aws-turning-on", turning_on, &open("public-address-status")),
    page(
        "settings-local-project-roles",
        || with_role(providers_project_account()),
        &[
            Step::ClientSeven,
            Step::Select(FOCUS),
            Step::OpenSettings,
            Step::Click("settings-page-providers"),
            Step::Click("provider-local"),
            Step::Click("local-credentials"),
            Step::Click("local-aws"),
            Step::ClickItem("Project roles"),
            Step::WaitFor("local-aws-project"),
        ],
    ),
];

fn no_role() -> TestHub {
    let hub = TestHub::builder().build_info(HubBuild::as_service()).build();
    conversation_on(&hub);
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(super) fn role(name: &str) -> AwsRole {
    let region = "us-west-2".to_owned().try_into().unwrap();
    AwsRole { arn: format!("arn:aws:iam::111122223333:role/{name}"), region }
}

fn with_role(hub: TestHub) -> TestHub {
    hub.set_aws_role(&"repo-1".into(), Some(role("roundhouse-agents")));
    hub
}

fn on(hub: TestHub) -> TestHub {
    hub.turn_on_public_address(PublicAddressStanding::On { hostname: HOSTNAME.into() });
    hub
}

fn saying(says: RoleTest) -> TestHub {
    let hub = on(with_role(no_role()));
    hub.wire().respond_seven("Aws.test_role", says);
    hub
}

fn works() -> TestHub {
    saying(RoleTest::Works)
}

fn refused() -> TestHub {
    let why = "Its account needs an identity provider for this hub’s public address, with sts.amazonaws.com as an \
               audience.";
    saying(RoleTest::Fails(format!("AWS refused this role. {why}")))
}

fn testing() -> TestHub {
    let hub = on(with_role(no_role()));
    hub.wire().hold_seven("Aws.test_role");
    hub
}

fn turning_on() -> TestHub {
    let hub = with_role(no_role());
    hub.turn_on_public_address(PublicAddressStanding::TurningOn);
    hub.hub().say_public_address_waits_for(TurningOnStep::Certificate);
    hub
}
