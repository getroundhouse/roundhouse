#![cfg(test)]
use gpui_kit::{ClipboardItem, TestAppContext};
use protocol::client::ClientRequest;
use protocol::client::aws::RoleTest;
use protocol::client::machines::{SaveFailure, SaveResult};
use protocol::client::projects::{ProjectList, Summary};
use protocol::client::roundhouse_link::{NoCertificate, PublicAddressStanding};
use protocol::fixtures::aws_role;
use protocol::model::{ProjectId, Rev};
use test_hub::TestHub;

use super::open_settings;
use crate::support::Ui;

const GITHUB: &str = "credentials-github";
const AWS: &str = "credentials-aws";
const ROLE: &str = "aws-role";
const REGION: &str = "aws-region";
const SAVE: &str = "save-aws-role";
const DISCARD: &str = "discard-aws-role";
const TEST: &str = "test-aws";
const STATUS: &str = "aws-status";
const REFUSED: &str = "aws-refused";
const NOT_SAVED: &str = "aws-role-refused";
const TURN_ON: &str = "turn-on-address";
const MANUAL: &str = "aws-manual-setup";
const COPY_POLICY: &str = "copy-policy";
const ASKED: &str = "Aws.test_role";
const ARN: &str = "arn:aws:iam::123456789012:role/Deploy";

fn on() -> PublicAddressStanding {
    PublicAddressStanding::On { hostname: "ada.hubs.example".into() }
}

/// A hub with a public address and a project. It signs no tokens, so it says a role fails until it's told what to say.
fn hub() -> (TestHub, ProjectId) {
    let hub = TestHub::new();
    let project = hub.project("notes");
    hub.turn_on_public_address(on());
    (hub, project)
}

fn hub_where_a_role_works() -> (TestHub, ProjectId) {
    let (hub, project) = hub();
    hub.wire().respond_seven(ASKED, RoleTest::Works);
    (hub, project)
}

fn open<'a>(cx: &'a mut TestAppContext, hub: &TestHub, project: &ProjectId) -> Ui<'a> {
    let mut ui = Ui::open_on(cx, hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-credentials");
    ui
}

fn open_aws<'a>(cx: &'a mut TestAppContext, hub: &TestHub, project: &ProjectId) -> Ui<'a> {
    let mut ui = open(cx, hub, project);
    ui.wait("the AWS tab", |ui| ui.has(AWS));
    ui.click(AWS);
    // The kit doesn't say a field is off, but one that is takes no focus.
    ui.wait("the hub to say the project's role", |ui| {
        ui.click(ROLE);
        ui.labelled("IAM role").first().is_some_and(|field| field.focused() == Some(true))
    });
    ui
}

fn type_over(ui: &mut Ui<'_>, field: &'static str, text: &str) {
    ui.click(field);
    ui.press("secondary-a");
    ui.press("backspace");
    ui.input(text);
}

fn copied(ui: &mut Ui<'_>, button: &'static str) -> String {
    ui.cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
    ui.click(button);
    ui.cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
}

fn holds(ui: &mut Ui<'_>, field: &'static str) -> String {
    ui.click(field);
    ui.press("secondary-a");
    ui.press("secondary-c");
    ui.cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
}

fn says(ui: &mut Ui<'_>, status: &str) {
    ui.wait(status, |ui| ui.label(STATUS).as_deref() == Some(status));
}

#[gpui_kit::test]
fn a_role_is_tried_once_its_saved_and_clearing_it_turns_aws_off(cx: &mut TestAppContext) {
    let (hub, project) = hub_where_a_role_works();
    let mut ui = open_aws(cx, &hub, &project);
    assert!(!ui.has(TEST) && !ui.has(SAVE));
    type_over(&mut ui, REGION, "us-west-2");
    assert!(!ui.has(SAVE), "a region without a role is nothing to save");

    type_over(&mut ui, ROLE, &format!(" {ARN} "));
    ui.click(SAVE);

    says(&mut ui, "Connected");
    assert!(!ui.has(SAVE));
    assert_eq!(holds(&mut ui, ROLE), ARN);
    assert_eq!(hub.asked().count(ASKED), 1);
    ui.click(TEST);
    ui.wait("the hub to try it again", |_| hub.asked().count(ASKED) == 2);
    says(&mut ui, "Connected");

    type_over(&mut ui, ROLE, "");
    ui.click(SAVE);
    ui.wait("no role", |ui| !ui.has(SAVE) && !ui.has(TEST));
    assert_eq!(hub.asked().count(ASKED), 2);
    ui.click(MANUAL);
    let policy = copied(&mut ui, COPY_POLICY);
    assert!(policy.contains("ACCOUNT_ID"), "{policy}");
}

#[gpui_kit::test]
fn what_cant_be_saved_says_why_and_stays_until_its_discarded(cx: &mut TestAppContext) {
    let (hub, project) = hub_where_a_role_works();
    hub.set_aws_role(&project, Some(aws_role("Deploy")));
    let mut ui = open_aws(cx, &hub, &project);

    type_over(&mut ui, REGION, "Oregon");
    ui.click(SAVE);
    assert_eq!(ui.labelled("Region, Not a region").len(), 1);
    type_over(&mut ui, REGION, "us-east-1");
    assert!(ui.labelled("Region, Not a region").is_empty());

    type_over(&mut ui, ROLE, "Deploy");
    ui.click(SAVE);
    assert_eq!(ui.labelled("IAM role, Not a role ARN").len(), 1);

    type_over(&mut ui, ROLE, ARN);
    hub.wire().respond_seven("Aws.save_role", SaveResult::Err(SaveFailure::Conflict("Someone changed it.".into())));
    ui.click(SAVE);
    ui.wait("the hub's refusal", |ui| ui.has(NOT_SAVED) && ui.on(SAVE));

    ui.click(DISCARD);
    assert!(!ui.has(SAVE));
    says(&mut ui, "Connected");
    type_over(&mut ui, REGION, "eu-west-1");
    assert!(ui.on(SAVE) && !ui.has(NOT_SAVED), "the last failure came back");
}

#[gpui_kit::test]
fn a_role_saved_elsewhere_shows_unless_someone_is_typing(cx: &mut TestAppContext) {
    let (hub, project) = hub_where_a_role_works();
    let mut ui = open_aws(cx, &hub, &project);

    hub.set_aws_role(&project, Some(aws_role("Deploy")));
    says(&mut ui, "Connected");
    assert!(!ui.has(SAVE), "the fields still hold what was saved before");

    type_over(&mut ui, ROLE, &aws_role("Mine").arn);
    hub.set_aws_role(&project, Some(aws_role("Theirs")));
    ui.wait("the role saved elsewhere to be tried", |_| hub.asked().count(ASKED) == 2);
    assert!(ui.has(SAVE), "what was being typed was lost");
    assert!(ui.off(SAVE), "saving it would undo a change they haven't seen");
    ui.click(DISCARD);
    assert!(!ui.has(SAVE));
    assert_eq!(holds(&mut ui, ROLE), aws_role("Theirs").arn);
}

#[gpui_kit::test]
fn a_refused_role_is_marked_on_its_tab_and_can_be_tried_again(cx: &mut TestAppContext) {
    let (hub, project) = hub();
    hub.set_aws_role(&project, Some(aws_role("Deploy")));
    let mut ui = open(cx, &hub, &project);

    ui.wait("the mark, with GitHub's tab open", |ui| ui.label(AWS).as_deref() == Some("AWS, needs attention"));
    assert_eq!(ui.label(GITHUB).as_deref(), Some("GitHub"));
    ui.click(AWS);
    assert!(ui.has(REFUSED) && ui.has(COPY_POLICY), "what to check in AWS wasn't shown");

    hub.wire().respond_seven(ASKED, RoleTest::Works);
    ui.click(TEST);
    says(&mut ui, "Connected");
    assert!(!ui.has(REFUSED) && !ui.has(COPY_POLICY));
    assert_eq!(ui.label(AWS).as_deref(), Some("AWS"));
}

#[gpui_kit::test]
fn manual_setup_stays_as_someone_left_it(cx: &mut TestAppContext) {
    let (hub, project) = hub();
    hub.set_aws_role(&project, Some(aws_role("Deploy")));
    let mut ui = open_aws(cx, &hub, &project);
    ui.wait("the refusal", |ui| ui.has(REFUSED));

    ui.click(MANUAL);
    assert!(!ui.has(COPY_POLICY));
    ui.click(TEST);
    ui.wait("the role to be refused again", |ui| hub.asked().count(ASKED) == 2 && ui.on(TEST));
    assert!(ui.has(REFUSED) && !ui.has(COPY_POLICY));

    ui.click(MANUAL);
    hub.wire().respond_seven(ASKED, RoleTest::Works);
    ui.click(TEST);
    says(&mut ui, "Connected");
    assert!(ui.has(COPY_POLICY));
}

#[gpui_kit::test]
fn someone_setting_up_a_role_turns_on_the_address_from_manual_setup(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("notes");
    let mut ui = open_aws(cx, &hub, &project);
    assert!(!ui.has(TURN_ON));

    ui.click(MANUAL);
    ui.wait("the address to be off", |ui| ui.has("aws-address-off"));
    assert!(!ui.has(COPY_POLICY));
    ui.click(TURN_ON);
    ui.wait("the address to be on", |ui| !ui.has("aws-address-off"));
    hub.hub().say_of_public_address(on(), false);
    ui.wait("what to enter in AWS", |ui| ui.has(COPY_POLICY));
    assert_eq!(ui.label(AWS).as_deref(), Some("AWS"));
}

#[gpui_kit::test]
fn a_role_waits_for_the_hubs_address_which_can_be_turned_on_there(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("notes");
    hub.set_aws_role(&project, Some(aws_role("Deploy")));
    hub.wire().respond_seven(ASKED, RoleTest::Works);
    let mut ui = open_aws(cx, &hub, &project);
    ui.wait("the address to be off", |ui| ui.has("aws-address-off"));
    assert!(ui.off(TEST) && !ui.has(MANUAL));

    ui.click(TURN_ON);
    ui.wait("the address to be on", |ui| !ui.has("aws-address-off"));
    hub.hub().say_of_public_address(PublicAddressStanding::NoCertificate { why: NoCertificate::Clock }, false);
    let trouble = "public-address-status";
    ui.wait("why it doesn't work yet", |ui| ui.label(trouble).is_some_and(|said| said.contains("clock")));
    assert_eq!(ui.label(AWS).as_deref(), Some("AWS, needs attention"));
    assert_eq!(hub.asked().count(ASKED), 0);

    hub.hub().say_of_public_address(on(), false);
    says(&mut ui, "Connected");
    assert!(!ui.has(trouble));
    ui.click(MANUAL);
    assert_eq!(copied(&mut ui, "copy-provider"), "https://oidc.ada.hubs.example");
    let policy = copied(&mut ui, COPY_POLICY);
    assert!(policy.contains(&format!("project:{project}")) && policy.contains("::123456789012:"), "{policy}");
    assert_eq!(ui.label(COPY_POLICY).as_deref(), Some("Copied"));
}

#[gpui_kit::test]
fn a_hub_from_before_aws_access_has_only_github(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("notes");
    let (_dir, source) = crate::support::direct_source(&hub);
    let connect = hub.connector_allowing(|request| {
        let known = request.method.name != "RoundhouseLink.public_address";
        async move { known }
    });
    let mut ui = Ui::open_on_source(cx, source.with_direct(connect));
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-credentials");

    ui.wait("GitHub alone", |ui| ui.has("project-github") && !ui.has(AWS));
    ui.click("git-settings");
    assert!(ui.has("settings-page-git") && !ui.has("project-github"));
}

#[gpui_kit::test]
fn a_hub_that_doesnt_say_what_a_projects_role_is_offers_no_aws(cx: &mut TestAppContext) {
    let (hub, project) = hub();
    let listed = Summary { id: project.clone(), name: "notes".into(), aws: None };
    hub.wire().respond_seven("Projects.summaries", ProjectList { through: Rev::default(), projects: vec![listed] });
    let mut ui = open(cx, &hub, &project);

    ui.wait("GitHub alone", |ui| ui.has("project-github") && !ui.has(AWS));
}

#[gpui_kit::test]
fn escape_still_closes_settings_after_leaving_a_field_for_the_other_tab(cx: &mut TestAppContext) {
    let (hub, project) = hub();
    let mut ui = open_aws(cx, &hub, &project);
    ui.click(ROLE);
    ui.click(GITHUB);
    ui.press("escape");
    ui.wait("Settings to close", |ui| !ui.has("project-github"));
}

#[gpui_kit::test]
fn a_project_login_is_saved_before_offering_to_switch_running_workspaces(cx: &mut TestAppContext) {
    use protocol::client::github_accounts::GithubLoginPreview;
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    hub.prepare_preview_providers(&project);
    hub.prepare_preview_logins(&project);
    let client = hub.connect("test").unwrap();
    let preview = || {
        client
            .call(GithubLoginPreview::Project { project: project.clone(), account: Some("gh-grace".into()) })
            .unwrap()
            .workspaces
    };
    let mut ui = open(cx, &hub, &project);
    ui.pick_item("project-github", "grace, Token");
    ui.wait("the inline action", |ui| ui.on("apply-github-now"));
    assert!(ui.on("project-github"));
    assert_eq!(hub.projects()[0].github_account, Some("gh-grace".into()));
    assert_eq!(hub.hub_settings().github.unwrap().account, Some("gh-ada".into()));
    assert_eq!(preview().len(), 2);
    ui.click("apply-github-now");
    ui.wait("the action to go away", |ui| !ui.has("apply-github-now"));
    assert!(preview().is_empty());
    ui.pick_item("project-github", "Hub default, ada");
    ui.wait("inheriting the default again", |ui| ui.on("apply-github-now"));
    assert_eq!(hub.projects()[0].github_account, None);
}

#[gpui_kit::test]
fn a_delayed_workspace_count_does_not_block_the_save_or_follow_the_person_to_another_page(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    hub.prepare_preview_providers(&project);
    hub.prepare_preview_logins(&project);
    let hold = hub.wire().hold(|r| matches!(r, ClientRequest::GithubLoginPreview(_)));
    let mut ui = open(cx, &hub, &project);
    ui.pick_item("project-github", "grace, Token");
    ui.wait("the preview to reach the wire", |ui| hold.held() == 1 && ui.on("project-github"));
    assert_eq!(hub.projects()[0].github_account, Some("gh-grace".into()));
    ui.click("settings-page-providers");
    ui.wait("remote provider", |ui| ui.has("provider-remote"));
    ui.click("provider-remote");
    hold.let_go();
    ui.click("test-provider");
    ui.wait("the connection test to finish", |ui| ui.has("provider-test-passed"));
    assert!(!ui.has("provider-github"));
    assert!(!ui.has("apply-github-now"));
}

#[gpui_kit::test]
fn an_agent_can_be_asked_to_set_up_a_role_or_fix_one_in_a_draft_added_to_whats_typed_once(cx: &mut TestAppContext) {
    let (hub, project) = hub();
    let mut ui = Ui::open_on(cx, &hub);
    ui.open_new_workspace();
    ui.input("After the release.");
    let open_aws = |ui: &mut Ui<'_>| {
        open_settings(ui);
        ui.click(format!("settings-page-project-{project}"));
        ui.click("project-credentials");
        ui.click(AWS);
    };

    for _ in 0..2 {
        open_aws(&mut ui);
        ui.wait("the offer to set it up", |ui| ui.on("set-up-aws"));
        ui.click("set-up-aws");
        ui.wait("New workspace in place of Settings", |ui| !ui.has("settings-back"));
        let draft = ui.dialog_text();
        assert!(draft.starts_with("After the release.\n\nSet up AWS access"), "{draft}");
        assert_eq!(draft.matches("Set up AWS access").count(), 1);
    }
    ui.input("to read logs.");
    assert!(ui.dialog_text().ends_with("Agents need to read logs."));
    assert!(hub.workspaces().is_empty(), "a workspace was made before the person sent the draft");

    hub.set_aws_role(&project, Some(aws_role("Deploy")));
    open_aws(&mut ui);
    ui.wait("the offer to fix it", |ui| ui.on("fix-aws"));
    ui.click("fix-aws");
    ui.wait("the fix in the draft", |ui| ui.dialog_text().contains("AWS refuses this project’s role."));
}
