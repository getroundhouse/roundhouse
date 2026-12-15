//! The real app in a real window, opened on a given view, for looking at it by eye or taking a screenshot. To start a
//! hub that isn't running, it needs the checkout's daemon, built with `cargo build -p daemon`.
//!
//!     cargo run -p desktop --example look -- some-workspace diff "Rename this"
//!     cargo run -p desktop --example look -- some-workspace click:model-picker
//!     cargo run -p desktop --example look -- some-workspace scroll:40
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

/// In tenths of a second: long enough for a hub to read a file.
const CLICK_WAITS: usize = 100;

const BUILD: protocol::Build = protocol::this_build!();
const BUILT_FROM: Option<&str> = built_from(BUILD, env!("CARGO_MANIFEST_DIR"));

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let checkout = Checkout::of_this_build(BUILT_FROM, desktop::checkout::take_note(&mut args));
    gpui_kit::application().with_assets(desktop::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.activate(true);
        // In its usual place, so one picture is the same size as the next.
        desktop::why_quit::say(checkout.as_ref(), cx);
        let hub = HubSource::paths().map(|paths| HubSource::local(paths, daemon(), BUILD)).expect("find the hub");
        let (hub, preview_providers) = providers::connect(hub, &args, cx);
        let opening = desktop::open_main_window(hub, checkout, desktop::Opens::InItsUsualPlace, cx);
        let args = args.clone();
        cx.spawn(async move |cx| {
            let (handle, view) = opening.await.expect("open a window");
            let wanted = args.first().cloned();
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let ready = view.update(cx, |v: &mut AppView, cx| {
                    if !matches!(v.linking(), Linking::Ready) {
                        return false;
                    }
                    if let Some(name) = &wanted
                        && let Some(id) =
                            v.records().workspaces().iter().find(|w| &w.name == name).map(|w| w.id.clone())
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
                .map(|target| SharedString::from(target.to_string()))
                .collect();
            if !clicks.is_empty() {
                click_each(handle, clicks, cx).await;
                return;
            }
            if args.get(1).map(String::as_str) != Some("diff") {
                return;
            }
            if let Some(text) = args.get(2) {
                comment_on_the_first_change(&view, text, cx);
            }
        })
        .detach();
    });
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

fn comment_on_the_first_change(view: &gpui_kit::Entity<AppView>, text: &str, cx: &mut gpui_kit::AsyncApp) {
    let (pane, hub) = view.read_with(cx, |v: &AppView, _| (v.panes[v.selected().unwrap()].clone(), v.hub().clone()));
    let id = pane.read_with(cx, |p, _| p.workspace().id.clone());
    let diff = hub.call(protocol::client::workspaces::WorkspaceDiff { id: id.clone() }).unwrap();
    if let Some((path, line)) = first_added_line(&diff.patch) {
        let (side, text, client_request_id) =
            (protocol::model::DiffSide::New, text.to_string(), Some(client_core::new_request_id()));
        let comment =
            protocol::client::comments::CommentAdd { workspace_id: id, path, side, line, text, client_request_id };
        hub.call(comment).unwrap();
    }
}

fn first_added_line(diff: &str) -> Option<(String, u32)> {
    let mut path = None;
    let mut line = 0u32;
    for text in diff.lines() {
        if let Some(p) = text.strip_prefix("+++ b/") {
            path = Some(p.to_string());
        } else if let Some(rest) = text.strip_prefix("@@ ") {
            let new = rest.split(' ').find(|part| part.starts_with('+'))?;
            line = new[1..].split(',').next()?.parse().ok()?;
        } else if text.starts_with('+') && !text.starts_with("+++") {
            return path.map(|p| (p, line));
        } else if !text.starts_with('-') {
            line += 1;
        }
    }
    None
}
