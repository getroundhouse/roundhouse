//! The real app in a real window, opened on a given view, for looking at it by eye or taking a screenshot. To start a
//! hub that isn't running, it needs the checkout's hub and worker, built with `cargo build -p daemon -p worker-app`.
//!
//!     cargo run -p desktop --example look -- some-workspace diff "Rename this"
//!     cargo run -p desktop --example look -- some-workspace click:model-picker
//!     cargo run -p desktop --example look -- some-workspace scroll:40
//!     cargo run -p desktop --example look -- --stack-review --note "Try Changes in a stack"
//!     cargo run -p desktop --example look -- --providers --note "Try the simulated image builds"
//!
//! Each `click:ID` presses what has that ID, in turn. With `diff`, a further argument adds a comment on the first
//! changed line. `probes.rs` has `scroll:PX`, `drag:PX` and `jump:K`. `--note TEXT` says why it's open.

#![expect(clippy::unwrap_used, clippy::expect_used, reason = "a test program, so failing loudly is what it should do")]

use std::path::Path;
use std::time::Duration;

use desktop::app::{AppView, HubSource, Linking};
use desktop::checkout::{Checkout, built_from};
use gpui_kit::SharedString;
use gpui_kit::test::TestWindowExt as _;
use local_hub::Daemon;

mod probes;
mod providers;
mod stacks;

/// In tenths of a second: long enough for a hub to read a file.
const CLICK_WAITS: usize = 100;

const BUILD: protocol::Build = protocol::this_build!();
const BUILT_FROM: Option<&str> = built_from(BUILD, env!("CARGO_MANIFEST_DIR"));

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let checkout = Checkout::of_this_build(BUILT_FROM, desktop::checkout::take_note(&mut args));
    let runtime = client_dial::ClientRuntime::new("roundhouse-client").expect("start client runtime");
    let handle = runtime.handle().clone();
    gpui_kit::application().with_assets(desktop::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.activate(true);
        // In its usual place, so one picture is the same size as the next.
        desktop::why_quit::say(checkout.as_ref(), cx);
        let hub =
            HubSource::paths().map(|paths| HubSource::local(handle, paths, daemon(), BUILD)).expect("find the hub");
        let hub = stacks::connect(hub, &mut args, cx);
        let (hub, preview_providers) = providers::connect(hub, &args, cx);
        let opening = desktop::open_main_window(hub, checkout, desktop::Opens::InItsUsualPlace, cx);
        let args = args.clone();
        cx.spawn(async move |cx| run_after_open(opening, args, preview_providers, cx).await).detach();
    });
}

async fn run_after_open(
    opening: gpui_kit::Task<anyhow::Result<(gpui_kit::AnyWindowHandle, gpui_kit::Entity<AppView>)>>,
    args: Vec<String>,
    preview_providers: bool,
    cx: &mut gpui_kit::AsyncApp,
) {
    let (handle, view) = opening.await.expect("open a window");
    let wanted = args.first().cloned();
    loop {
        cx.background_executor().timer(Duration::from_millis(100)).await;
        let ready = view.update(cx, |v: &mut AppView, cx| {
            if !matches!(v.linking(), Linking::Ready) {
                return false;
            }
            if let Some(name) = &wanted
                && let Some(id) = v.records().workspaces().iter().find(|w| &w.name == name).map(|w| w.id.clone())
                && v.selected() != Some(&id)
            {
                v.select(id, cx);
            }
            v.selected().is_some_and(|id| v.panes.contains_key(id))
        });
        if ready {
            break;
        }
    }
    if preview_providers {
        providers::open(handle, cx).await;
        return;
    }
    if let Some(probe) = args.get(1).and_then(|arg| probes::Probe::parse(arg)) {
        probe.run(&handle, &view, cx).await;
        cx.update(|cx| desktop::why_quit::done("its probe finished", cx));
        return;
    }
    // Each once it's drawn, since what a click opens can take a moment to load.
    let clicks: Vec<SharedString> = args
        .iter()
        .skip(1)
        .filter_map(|arg| arg.strip_prefix("click:"))
        .map(|arg| SharedString::from(arg.to_string()))
        .collect();
    if !clicks.is_empty() {
        click_each(handle, clicks, cx).await;
        return;
    }
    if args.get(1).map(String::as_str) != Some("diff") {
        return;
    }
    if let Some(text) = args.get(2) {
        comment_on_the_first_change(&view, text, cx).await;
    }
}

/// The checkout's daemon, which Cargo builds a folder above an example.
fn daemon() -> Daemon {
    let this = std::env::current_exe().expect("find this program");
    let built = this.parent().and_then(Path::parent).expect("an example is built in a folder of the build's");
    Daemon::in_place(built.join(protocol::paths::daemon_file()))
}

async fn click_each(handle: gpui_kit::AnyWindowHandle, targets: Vec<SharedString>, cx: &mut gpui_kit::AsyncApp) {
    for target in targets {
        for _ in 0..CLICK_WAITS {
            let drawn = handle.update(cx, |_, window, _| window.try_find(target.clone()).is_some());
            if drawn.unwrap_or(false) {
                break;
            }
            cx.background_executor().timer(Duration::from_millis(100)).await;
        }
        let _ = handle.update(cx, |_, window, cx| window.click(target, cx));
    }
}

async fn comment_on_the_first_change(view: &gpui_kit::Entity<AppView>, text: &str, cx: &mut gpui_kit::AsyncApp) {
    use protocol::model::{FileDiffBody, Observed};

    let (id, hub) = view.read_with(cx, |v: &AppView, _| (v.selected().unwrap().clone(), v.hub().clone()));
    let records = hub.records().unwrap();
    let _following = records.follow_workspace(&id);
    for _ in 0..CLICK_WAITS {
        let snapshot = records.snapshot();
        let Some(Observed::Current { value } | Observed::AsOf { value, .. }) = snapshot.workspace_changes(&id) else {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            continue;
        };
        for file in &value.files {
            let diff = hub.read_file_diff(&id, &file.at(), file.from.as_deref(), file.version.as_ref()).unwrap();
            if let Some(FileDiffBody::Patch { patch, .. }) = diff.map(|diff| diff.body)
                && let Some(line) = first_added_line(&patch)
            {
                let comment = protocol::client::comments::CommentAdd {
                    workspace_id: id,
                    path: file.path.clone(),
                    side: protocol::model::DiffSide::New,
                    line,
                    range: None,
                    text: text.to_string(),
                    client_request_id: Some(client_core::new_request_id()),
                };
                hub.call(comment).unwrap();
                return;
            }
        }
        return;
    }
}

fn first_added_line(diff: &str) -> Option<u32> {
    let mut line = 0u32;
    for text in diff.lines() {
        if let Some(rest) = text.strip_prefix("@@ ") {
            let new = rest.split(' ').find(|part| part.starts_with('+'))?;
            line = new[1..].split(',').next()?.parse().ok()?;
        } else if text.starts_with('+') && !text.starts_with("+++") {
            return Some(line);
        } else if !text.starts_with('-') {
            line += 1;
        }
    }
    None
}
