//! Open with `look --providers --note "…"`. A real in-memory hub and a stand-in provider. No commands are executed.
use std::time::Duration;

use desktop::app::HubSource;
use gpui_kit::test::TestWindowExt as _;
use test_hub::TestHub;

pub(super) fn connect(hub: HubSource, args: &[String], cx: &gpui_kit::App) -> (HubSource, Option<String>) {
    if args.first().is_none_or(|arg| arg != "--providers") {
        return (hub, None);
    }
    let preview = preview();
    let id = preview.projects()[0].id.to_string();
    let hub = hub.with_direct(preview.connector());
    let mut keep = Some(preview);
    cx.on_app_quit(move |_| {
        drop(keep.take());
        async {}
    })
    .detach();
    (hub, Some(id))
}

pub(super) async fn open(handle: gpui_kit::AnyWindowHandle, id: &str, cx: &mut gpui_kit::AsyncApp) {
    cx.update(|cx| cx.dispatch_action(&desktop::OpenSettings));
    let targets =
        vec![format!("settings-page-project-{id}").into(), "project-providers".into(), "provider-remote".into()];
    super::click_each(handle, targets, cx).await;
    for _ in 0..super::CLICK_WAITS {
        cx.background_executor().timer(Duration::from_millis(100)).await;
        if handle.update(cx, |_, window, _| window.try_find("image-agent").is_some()).unwrap_or(false) {
            eprintln!("Machine providers preview opened on Base image.");
            return;
        }
    }
    eprintln!("The preview did not reach Base image.");
}

fn preview() -> TestHub {
    let hub = TestHub::builder().clock(hub::Clock::system()).with_image_provider().runs_no_browser().build();
    hub.on_prompt(suggest);
    let project = hub.project("roundhouse");
    hub.workspace(&project, "preview");
    hub.prepare_preview_images(&project);
    hub
}

async fn suggest(mut turn: test_hub::AgentTurn) {
    use serde_json::json;
    let Ok(project) = turn.call_tool("get_project", json!({})).await else { return };
    let setup = &project["images"][0];
    let Some(before) = setup["script"].as_str() else { return };
    let tests = "(cd roundhouse && cargo test --locked --no-run)";
    let script = if before.contains(tests) {
        before.replace(tests, "(cd roundhouse && cargo test --locked)")
    } else {
        format!("{before}\n{tests}")
    };
    turn.say("This is a preview. I can propose a script change so you can try the approval flow. The stand-in worker won’t execute any commands.");
    let change = json!({
        "provider": setup["provider"],
        "revision": setup["revision"],
        "script": script,
        "reason": "Prepare the test binaries so new workspaces can reuse them.",
    });
    match turn.call_tool("update_project", change).await {
        Ok(_) => turn.say("The hub saved the script and started a simulated build."),
        Err(error) => turn.say(error.message),
    };
}
