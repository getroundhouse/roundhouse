use gpui_kit::TestAppContext;
use protocol::model::ImageState;
use test_hub::TestHub;

use super::open_settings;
use crate::support::Ui;

fn click_remote(ui: &mut Ui<'_>) {
    ui.wait("the remote provider", |ui| ui.has("provider-remote"));
    ui.click("provider-remote");
}

#[gpui_kit::test]
fn project_scripts_are_separate_from_rebuilding_and_rolling_back_a_provider_image(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-scripts");
    ui.wait("project scripts", |ui| ui.has("Setup script"));
    assert!(!ui.has("rebuild"));
    assert!(!ui.has("size"));
    ui.click("project-providers");
    click_remote(&mut ui);
    ui.wait("Base image", |ui| ui.has("rebuild"));
    ui.click("rebuild");
    ui.wait("the first image", |_| hub.projects()[0].images.first().is_some_and(|b| b.state == ImageState::Current));
    let first = hub.projects()[0].images[0].id.clone();
    ui.wait("first build log", |ui| ui.has(format!("log-{first}")) && ui.on("rebuild"));
    ui.click("rebuild");
    ui.wait("the previous image to become available for rollback", |ui| {
        let ready = ui.view().records().projects()[0]
            .images
            .iter()
            .any(|build| build.id == first && build.state == ImageState::Available);
        ready && ui.on("rebuild")
    });
    ui.click("Build history");
    let actions = format!("build-actions-{first}");
    ui.wait("the older image", |ui| ui.on(actions.clone()));
    ui.click(actions);
    ui.click_menu_item("Roll back…");
    assert_eq!(hub.projects()[0].images[1].state, ImageState::Available);
    ui.click("confirm");
    ui.wait("the rolled back image", |_| hub.projects()[0].images[1].state == ImageState::Current);
}

#[gpui_kit::test]
fn an_image_script_is_edited_discarded_then_saved_and_built_on_the_named_provider_only(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    click_remote(&mut ui);
    ui.click("write");
    ui.click("Image script");
    ui.input("echo discard");
    ui.wait("the changed script", |ui| ui.has("discard"));
    ui.click("discard");
    assert!(hub.projects()[0].machines.is_empty());
    ui.click("write");
    ui.click("Image script");
    ui.input("echo ready");
    ui.wait("Save and rebuild", |ui| ui.on("save"));
    ui.click("save");
    ui.wait("the image to build", |_| {
        hub.projects()[0].images.first().is_some_and(|image| image.state == ImageState::Current)
    });
    let record = &hub.projects()[0];
    assert_eq!(record.machines.len(), 1);
    assert_eq!(record.machines[&"remote".into()].image, "echo ready");
    ui.wait("the saved script", |ui| !ui.has("save") && ui.has("Image script"));
    assert!(record.workspace_scripts.as_ref().unwrap().setup.is_empty());
    ui.click("project-scripts");
    ui.wait("the project fields", |ui| ui.has("Setup script"));
    ui.click("Setup script");
    ui.input("echo setup");
    ui.wait("the other draft", |ui| ui.on("save"));
    ui.click("save");
    ui.wait("the saved setup", |_| hub.projects()[0].workspace_scripts.as_ref().unwrap().setup == "echo setup");
    assert_eq!(hub.projects()[0].images.len(), 1);
}

#[gpui_kit::test]
fn an_ordinary_setup_chat_on_the_chosen_provider_can_only_rebuild_with_a_persons_approval(cx: &mut TestAppContext) {
    use protocol::event::EventBody;
    use serde_json::json;
    let hub = TestHub::builder().with_image_provider().scripted_agent().build();
    let project = hub.project("roundhouse");
    hub.on_prompt(|mut turn| async move {
        let read = turn.call_tool("get_project", json!({})).await.unwrap();
        let image = &read["images"][0];
        turn.say("I can prepare the dependencies when the image builds.");
        let change = json!({
            "revision": image["revision"],
            "provider": image["provider"],
            "reason": "Build the dependencies once.",
            "script": "echo ready",
        });
        turn.call_tool("update_project", change).await.unwrap();
    });
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    click_remote(&mut ui);
    ui.click("image-agent");
    ui.wait("a workspace on the chosen provider", |_| hub.workspaces().iter().any(|w| w.provider.as_str() == "remote"));
    ui.wait("the chat in place of Settings", |ui| !ui.has("settings-back"));
    ui.wait("the project request", |ui| {
        ui.events().iter().any(|event| matches!(event.body, EventBody::ApprovalRequested { .. }))
    });
    let event =
        ui.events().into_iter().find(|event| matches!(event.body, EventBody::ApprovalRequested { .. })).unwrap();
    let approve = gpui_kit::ElementId::NamedInteger("approve-image".into(), event.seq.get());
    ui.wait("the inline approval", |ui| ui.has(approve.clone()));
    assert!(hub.projects()[0].machines.is_empty());
    assert_eq!(hub.projects()[0].images.len(), 1);
    ui.click(approve);
    ui.wait("the accepted script", |_| {
        hub.projects()[0].machines.values().any(|settings| settings.image == "echo ready")
    });
    ui.wait("the new image", |_| {
        hub.projects()[0].images.len() == 2 && hub.projects()[0].images[0].state == ImageState::Current
    });
}

#[gpui_kit::test]
fn local_opens_the_hub_settings_from_the_project(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    ui.wait("the remote provider", |ui| ui.has("provider-remote"));
    ui.click("configure-local");
    ui.wait("Local", |ui| ui.has("Agent installations"));
    ui.click("Agent installations");
    ui.wait("Claude installation", |ui| ui.has("cli-claude"));
}

#[gpui_kit::test]
fn a_person_adds_a_size_and_can_switch_back_to_it_after_using_the_provider_default(cx: &mut TestAppContext) {
    use protocol::provider::Size;
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    click_remote(&mut ui);
    ui.click("size");
    ui.click_menu_item("Custom size…");
    assert!(ui.off("size-add"));
    ui.click("size-cpus");
    ui.input("3");
    ui.click("size-memory");
    ui.input("0");
    assert!(ui.off("size-add"));
    ui.press("backspace");
    ui.input("5.5");
    ui.wait("a valid size", |ui| ui.on("size-add"));
    ui.click("size-add");
    let custom = Size { cpus: 3, memory_mib: 5632 };
    // Wait for the window's project, since that record supplies the size menu.
    let ready = |ui: &Ui<'_>, chosen| {
        let view = ui.view();
        let record = &view.records().projects()[0];
        record.images.is_empty() && record.machines.get(&"remote".into()).is_some_and(|m| m.size == chosen)
    };
    ui.wait("new size", |ui| ready(ui, Some(custom)) && ui.on("size"));
    ui.click("size");
    ui.click_menu_item("Use provider default");
    ui.wait("provider default", |ui| ready(ui, None) && ui.on("size"));
    ui.click("size");
    ui.click_menu_item("3 CPUs  ·  5.5 GiB");
    ui.wait("using the saved size again", |ui| ready(ui, Some(custom)));
    assert_eq!(hub.projects()[0].machines[&"remote".into()].sizes, [custom]);
}

#[gpui_kit::test]
fn deleting_the_last_image_needs_confirmation_and_keeps_its_build_log(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    click_remote(&mut ui);
    ui.click("rebuild");
    ui.wait("current image", |ui| {
        let ready = ui.view().records().projects()[0].images.first().is_some_and(|i| i.state == ImageState::Current);
        ready && ui.on("rebuild")
    });
    let id = hub.projects()[0].images[0].id.clone();
    let actions = format!("build-actions-{id}");
    ui.click("Build history");
    ui.wait("image ready for deletion", |ui| ui.on(actions.clone()));
    ui.click(actions.clone());
    assert!(ui.labelled("Roll back…").is_empty());
    ui.click_menu_item("Delete image…");
    ui.click("delete-image-keep");
    assert_eq!(hub.projects()[0].images[0].state, ImageState::Current);

    ui.pick_item(&actions, "Delete image…");
    hub.wire().held_replies.hold();
    ui.click("delete-image-act");
    ui.wait("deleted image", |ui| ui.view().records().projects()[0].images[0].state == ImageState::Removed);
    ui.click(actions.clone());
    assert!(ui.labelled("Delete image…").is_empty());
    assert!(ui.labelled("Roll back…").is_empty());
    ui.click_menu_item("View build log");
    assert!(ui.off("size"));

    hub.wire().held_replies.let_go();
    ui.wait("the delete reply", |ui| ui.on("size"));
    ui.pick_item(&actions, "Close log");
    ui.pick_item(&actions, "View build log");
}

#[gpui_kit::test]
fn narrowing_history_keeps_the_menu_on_the_right_and_the_log_on_the_same_build(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};

    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    hub.prepare_preview_images(&project);
    let builds = &hub.projects()[0].images;
    let current = format!("build-actions-{}", builds[0].id);
    let older = format!("build-actions-{}", builds[1].id);
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    click_remote(&mut ui);
    ui.click("Build history");
    ui.cx.simulate_window_resize(ui.handle, size(px(1320.0), px(860.0)));
    ui.wait("both builds", |ui| ui.on(older.clone()));
    let wide = ui.bounds(older.clone()).top() - ui.bounds(current.clone()).top();
    assert_eq!(ui.bounds(current.clone()).right(), ui.bounds(older.clone()).right());
    ui.pick_item(&older, "View build log");
    ui.cx.simulate_window_resize(ui.handle, size(px(1040.0), px(860.0)));
    ui.frame();
    let narrow = ui.bounds(older.clone()).top() - ui.bounds(current.clone()).top();
    assert!(narrow > wide, "the figures move to a line underneath the build");
    assert!(ui.bounds(older.clone()).right() <= ui.bounds("settings-body").right());
    assert_eq!(ui.bounds(current.clone()).right(), ui.bounds(older.clone()).right());
    ui.pick_item(&older, "Close log");
    ui.pick_item(&older, "Roll back…");
    ui.click("cancel");
    assert_eq!(hub.projects()[0].images[0].state, ImageState::Current);
}

#[gpui_kit::test]
fn a_hub_size_is_available_to_a_project_and_its_preference_can_follow_the_hub_again(cx: &mut TestAppContext) {
    use protocol::provider::Size;
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    let remote = protocol::model::ProviderName::from("remote");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-providers");
    click_remote(&mut ui);
    ui.click("Machine sizes");
    ui.click("add-size");
    ui.click("size-name");
    ui.input("Build");
    ui.click("size-cpus");
    ui.input("6");
    ui.click("size-memory");
    ui.input("12");
    ui.click("size-add");
    ui.wait("a saved size", |ui| ui.on("size-Build"));
    ui.pick_item("default-size", "Build, 6 CPUs  ·  12 GiB");
    ui.wait("the provider default", |ui| {
        ui.view().records().providers().iter().any(|p| {
            p.name == remote
                && p.settings.as_ref().and_then(|s| s.size(None)) == Some(Size { cpus: 6, memory_mib: 12288 })
        })
    });
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    ui.wait("project default menu", |ui| ui.on("project-default"));
    ui.pick_item("project-default", "remote, Build Studio");
    ui.wait("the project default", |ui| {
        ui.view().records().projects()[0].preferred_provider() == Some(&remote) && ui.on("project-default")
    });
    ui.pick_item("project-default", "Use hub default, Local");
    ui.wait("following the hub", |ui| {
        ui.view().records().projects()[0].preferred_provider().is_none() && ui.on("project-default")
    });
    click_remote(&mut ui);
    ui.pick_item("size", "Build, 6 CPUs  ·  12 GiB");
    ui.wait("using the named size", |_| hub.projects()[0].machines[&remote].preset.as_deref() == Some("Build"));
    assert!(hub.projects()[0].images.is_empty());
    ui.click("provider-settings");
    ui.wait("the shared provider", |ui| ui.has("test-provider"));
}

#[gpui_kit::test]
fn adding_a_dedicated_provider_limits_the_list_and_removing_it_reaches_clients(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    let other = hub.project("timetable");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-providers");
    ui.wait("provider list", |ui| ui.on("add-provider"));
    ui.click("add-provider");
    ui.pick_item("new-access", "roundhouse");
    ui.click("confirm-add-provider");
    ui.wait("a new connection", |ui| ui.view().records().providers().iter().any(|p| p.label() == "Microsandbox"));
    let id = ui.view().records().providers().iter().find(|p| p.label() == "Microsandbox").unwrap().name.clone();
    let row = || format!("provider-{id}");
    ui.click(format!("settings-page-project-{other}"));
    ui.click("project-providers");
    assert!(!ui.has(row()));
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    ui.wait("only the chosen project sees it", |ui| ui.has(row()));
    ui.click("manage-providers");
    ui.wait("new provider in hub list", |ui| ui.has(row()));
    ui.click(row());
    ui.click("provider-name");
    ui.press("secondary-a");
    ui.input("Build farm");
    ui.click("save-provider-name");
    ui.wait("renamed connection", |ui| {
        ui.view().records().providers().iter().any(|p| p.name == id && p.label() == "Build farm")
            && ui.on("remove-provider")
    });
    ui.click("remove-provider");
    ui.click("confirm-remove-provider");
    ui.wait("the provider disappears", |ui| ui.has("add-provider") && !ui.has(row()));
}

#[gpui_kit::test]
fn a_connection_test_replaces_the_live_status_without_moving_the_form(cx: &mut TestAppContext) {
    use std::time::Duration;

    use protocol::client::ClientRequest;

    let hub = TestHub::builder().with_image_provider().build();
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-providers");
    click_remote(&mut ui);
    let top = ui.bounds("provider-name").top();
    assert!(ui.has("provider-status"));
    let hold = hub.wire().hold(|r| matches!(r, ClientRequest::ChangeProvider(_)));
    ui.click("test-provider");
    ui.wait("the inline connection test", |ui| hold.held() == 1 && ui.has("provider-testing"));
    assert!(!ui.has("provider-status"));
    assert!(!ui.on("test-provider"));
    assert_eq!(ui.bounds("provider-name").top(), top);
    hold.let_go();
    ui.wait("the result beside Test connection", |ui| ui.has("provider-test-passed"));
    assert!(!ui.has("provider-status"));
    assert_eq!(ui.bounds("provider-name").top(), top);
    ui.cx.executor().advance_clock(Duration::from_secs(3));
    ui.wait("the live status again", |ui| ui.has("provider-status"));
    assert!(!ui.has("provider-test-passed"));
    assert!(!ui.labelled("Connected").is_empty());
}

#[gpui_kit::test]
fn a_failed_connection_test_keeps_its_details_on_the_provider_that_was_tested(cx: &mut TestAppContext) {
    use std::time::Duration;

    use protocol::client::{ApiError, ClientRequest, ErrorCode};
    let hub = TestHub::builder().with_image_provider().build();
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click("settings-page-providers");
    click_remote(&mut ui);
    let top = ui.bounds("provider-name").top();
    ui.click("test-provider");
    ui.wait("the first test passes", |ui| ui.has("provider-test-passed"));
    hub.wire().refuse(
        |r| matches!(r, ClientRequest::ChangeProvider(_)),
        ApiError::new(ErrorCode::Unavailable, "The provider could not list its machines."),
    );
    ui.click("test-provider");
    ui.wait("the failed test", |ui| ui.has("provider-test-failed"));
    ui.cx.executor().advance_clock(Duration::from_secs(3));
    assert!(ui.has("provider-test-failed"), "the previous test's timer must not clear this error");
    assert!(!ui.has("provider-status"));
    assert!(ui.on("test-provider"));
    assert_eq!(ui.bounds("provider-name").top(), top);
    ui.click("provider-test-failed");
    ui.wait("connection error details", |ui| ui.has("close-test-error"));
    ui.click("close-test-error");
    ui.click("provider-local");
    assert!(ui.has("provider-status"));
    assert!(!ui.has("provider-test-failed"));
}
