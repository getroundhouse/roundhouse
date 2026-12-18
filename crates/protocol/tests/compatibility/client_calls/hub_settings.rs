//! A hub's settings, as a client changes them and as the hub answers with them, spelled out. A setting a hub says
//! nothing of, such as one an older hub doesn't have, is left not known.

use protocol::client::{ClientRequest, ClientResponse, admin};
use protocol::model::{GithubSettings, HubSettings, HubSettingsChange, Rev};

use super::{answered, asked};

/// Says only the settings it changes.
fn configures(settings: HubSettingsChange, expected: &str) {
    asked(ClientRequest::HubConfigure(admin::HubConfigure { settings }), expected);
}

#[test]
fn every_change_to_the_hubs_settings_keeps_its_form() {
    let unchanged = HubSettingsChange::default;
    configures(
        HubSettingsChange { keep_awake: Some(false), ..unchanged() },
        r#"{"method":"hub_configure","keep_awake":false}"#,
    );
    configures(
        HubSettingsChange { allow_asked_in_full_access: Some(true), ..unchanged() },
        r#"{"method":"hub_configure","allow_asked_in_full_access":true}"#,
    );
    configures(
        HubSettingsChange { browser_on: Some(true), ..unchanged() },
        r#"{"method":"hub_configure","browser_on":true}"#,
    );
    configures(
        HubSettingsChange { computer_on: Some(true), ..unchanged() },
        r#"{"method":"hub_configure","computer_on":true}"#,
    );
    configures(
        HubSettingsChange { codex_apps_on: Some(true), ..unchanged() },
        r#"{"method":"hub_configure","codex_apps_on":true}"#,
    );
    configures(
        HubSettingsChange { auto_update: Some(false), ..unchanged() },
        r#"{"method":"hub_configure","auto_update":false}"#,
    );
    configures(
        HubSettingsChange { local_project_github: Some(true), ..unchanged() },
        r#"{"method":"hub_configure","local_project_github":true}"#,
    );
    configures(unchanged(), r#"{"method":"hub_configure"}"#);
}

#[test]
fn a_hubs_settings_keep_their_form() {
    let settings = |github| HubSettings {
        clones: None,
        account_defaults: None,
        keep_awake: false,
        allow_asked_in_full_access: Some(true),
        browser_on: None,
        computer_on: None,
        codex_apps_on: None,
        project_tool_servers: false,
        auto_update: None,
        local_project_github: None,
        github,
        rev: Rev::new(3),
    };
    let github =
        |account| Some(GithubSettings { account, sent: None, left_to_machine: Vec::new(), set_up: Vec::new() });
    let clones = Some(protocol::model::CloneSettings { managed: false, folder: Some("/src".into()) });
    let cases = [
        (settings(None), r#"{"result":"hub_settings","keep_awake":false,"allow_asked_in_full_access":true,"rev":3}"#),
        (
            HubSettings { project_tool_servers: true, ..settings(None) },
            r#"{"result":"hub_settings","keep_awake":false,"project_tool_servers":true,"allow_asked_in_full_access":true,"rev":3}"#,
        ),
        (
            settings(github(Some("g".into()))),
            r#"{"result":"hub_settings","keep_awake":false,"allow_asked_in_full_access":true,"github":{"account":"g"},"rev":3}"#,
        ),
        // No default, on a hub that keeps GitHub accounts.
        (
            settings(github(None)),
            r#"{"result":"hub_settings","keep_awake":false,"allow_asked_in_full_access":true,"github":{"account":null},"rev":3}"#,
        ),
        (
            HubSettings { browser_on: Some(true), ..settings(None) },
            r#"{"result":"hub_settings","keep_awake":false,"allow_asked_in_full_access":true,"browser_on":true,"rev":3}"#,
        ),
        (
            HubSettings { clones, ..settings(None) },
            r#"{"result":"hub_settings","clones":{"managed":false,"folder":"/src"},"keep_awake":false,"allow_asked_in_full_access":true,"rev":3}"#,
        ),
        (
            HubSettings { computer_on: Some(false), ..settings(None) },
            r#"{"result":"hub_settings","keep_awake":false,"allow_asked_in_full_access":true,"computer_on":false,"rev":3}"#,
        ),
        (
            HubSettings { codex_apps_on: Some(false), ..settings(None) },
            r#"{"result":"hub_settings","keep_awake":false,"allow_asked_in_full_access":true,"codex_apps_on":false,"rev":3}"#,
        ),
        (
            HubSettings { auto_update: Some(true), ..settings(None) },
            r#"{"result":"hub_settings","keep_awake":false,"allow_asked_in_full_access":true,"auto_update":true,"rev":3}"#,
        ),
        (
            HubSettings { local_project_github: Some(false), ..settings(None) },
            r#"{"result":"hub_settings","keep_awake":false,"allow_asked_in_full_access":true,"local_project_github":false,"rev":3}"#,
        ),
    ];
    for (reply, expected) in cases {
        answered(ClientResponse::HubSettings(reply), expected);
    }
}

#[test]
fn hub_settings_that_say_nothing_of_allowing_tools_the_browser_apps_updating_or_github_leave_each_not_known() {
    let unsaid: ClientResponse =
        serde_json::from_str(r#"{"result":"hub_settings","keep_awake":true,"rev":3}"#).unwrap();
    let settings = HubSettings {
        clones: None,
        account_defaults: None,
        keep_awake: true,
        allow_asked_in_full_access: None,
        browser_on: None,
        computer_on: None,
        codex_apps_on: None,
        project_tool_servers: false,
        auto_update: None,
        local_project_github: None,
        github: None,
        rev: Rev::new(3),
    };
    assert_eq!(unsaid, ClientResponse::HubSettings(settings));
}
