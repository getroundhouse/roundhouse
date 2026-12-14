use gpui_kit::TestAppContext;
use protocol::model::ImageState;
use test_hub::TestHub;

use super::open_settings;
use crate::support::Ui;

#[gpui_kit::test]
fn a_provider_without_images_has_scripts_and_one_with_images_can_rebuild_and_roll_back(cx: &mut TestAppContext) {
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    ui.click("provider-local");
    ui.wait("Local workspace scripts", |ui| ui.has("all-providers"));
    assert!(!ui.has("rebuild"));
    assert!(!ui.has("size"));
    ui.click("all-providers");
    ui.click("provider-remote");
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
    ui.click("provider-remote");
    ui.click("write");
    ui.click("Image script");
    ui.input("echo discard");
    ui.wait("the changed script", |ui| ui.has("discard"));
    ui.click("discard");
    assert!(hub.projects()[0].machines.is_empty());
    ui.click("write");
    ui.click("Image script");
    ui.input("echo ready");
    ui.click("Workspace scripts");
    ui.click("Setup script");
    ui.input("echo setup");
    ui.click("Base image");
    ui.wait("Save and rebuild", |ui| ui.on("save"));
    ui.click("save");
    ui.wait("the image to build", |_| {
        hub.projects()[0].images.first().is_some_and(|image| image.state == ImageState::Current)
    });
    let record = &hub.projects()[0];
    assert_eq!(record.machines.len(), 1);
    assert_eq!(record.machines[&"remote".into()].image, "echo ready");
    ui.wait("the saved script", |ui| !ui.has("save") && ui.has("Image script"));
    assert!(record.machines[&"remote".into()].setup.is_empty());
    ui.click("Workspace scripts");
    ui.wait("the other draft", |ui| ui.on("save"));
    ui.click("save");
    ui.wait("the saved setup", |_| hub.projects()[0].machines[&"remote".into()].setup == "echo setup");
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
    ui.click("provider-remote");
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
fn the_provider_list_has_no_dead_space_between_rows(cx: &mut TestAppContext) {
    use gpui_kit::{point, px};
    let hub = TestHub::builder().with_image_provider().build();
    let project = hub.project("roundhouse");
    let mut ui = Ui::open_on(cx, &hub);
    open_settings(&mut ui);
    ui.click(format!("settings-page-project-{project}"));
    ui.click("project-providers");
    let local = ui.bounds("provider-local");
    let remote = ui.bounds("provider-remote");
    assert_eq!(local.bottom(), remote.top());
    ui.click_at(point(local.center().x, local.bottom() - px(1.0)));
    ui.wait("Local", |ui| ui.has("Setup script"));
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
    ui.click("provider-remote");
    ui.click("size");
    ui.click_menu_item("Add size…");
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
    // The menu uses the window's project. The hub can finish the build before that record arrives.
    let ready = |ui: &Ui<'_>, count, chosen| {
        let view = ui.view();
        let record = &view.records().projects()[0];
        record.images.len() == count
            && record.images[0].state == ImageState::Current
            && record.machines[&"remote".into()].size == chosen
    };
    ui.wait("new size", |ui| ready(ui, 1, Some(custom)) && ui.on("size"));
    ui.click("size");
    ui.click_menu_item("Provider default");
    ui.wait("provider default", |ui| ready(ui, 2, None) && ui.on("size"));
    ui.click("size");
    ui.click_menu_item("3 CPUs  ·  5.5 GiB");
    ui.wait("using the saved size again", |ui| ready(ui, 3, Some(custom)));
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
    ui.click("provider-remote");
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
    ui.click("delete-image-act");
    ui.wait("deleted image", |ui| ui.view().records().projects()[0].images[0].state == ImageState::Removed);
    ui.click(actions.clone());
    assert!(ui.labelled("Delete image…").is_empty());
    assert!(ui.labelled("Roll back…").is_empty());
    ui.click_menu_item("View build log");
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
    ui.click("provider-remote");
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
