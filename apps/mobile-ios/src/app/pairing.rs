use client_endpoint::Route;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _, Window, div,
};
use look::{AppIconSize, AppIconStyle, ButtonKind, Corner, FieldKind, Shaped as _, Space, Type, Typeset as _};
use protocol::pairing::PairingLink;

use super::{MobileApp, Panel};
use crate::chrome::{self, TAPPED};

pub(super) enum Pairing {
    Idle,
    Busy { hub: SharedString, _task: Task<()> },
    Failed(SharedString),
}

/// Its model, such as `iPad`, since iOS doesn't tell an app the name its owner gave it.
#[cfg(target_os = "ios")]
fn device_name() -> String {
    // Pairing starts on the main thread, which is the only one UIKit answers on.
    objc2::MainThreadMarker::new().map_or_else(
        || "iPhone".to_string(),
        |main_thread| objc2_ui_kit::UIDevice::currentDevice(main_thread).model().to_string(),
    )
}

#[cfg(not(target_os = "ios"))]
fn device_name() -> String {
    "iPhone".to_string()
}

impl MobileApp {
    pub(super) fn pair(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        // A code works once, and the first link is already using it.
        if matches!(self.pairing, Pairing::Busy { .. }) {
            return;
        }
        match PairingLink::parse(url.trim()) {
            Ok(link) => self.start_pairing(link, window, cx),
            Err(e) => self.pairing = Pairing::Failed(format!("That isn't a pairing link: {e}").into()),
        }
        cx.notify();
    }

    fn start_pairing(&mut self, link: PairingLink, window: &mut Window, cx: &mut Context<Self>) {
        let hub = link.hub_name.clone().into();
        let device = device_name();
        let runtime = self.runtime.clone();
        let vault = self.vault.clone();
        let pairing = self.pairings.current(&link.hub_key.clone().into());
        let task = cx.spawn_in(window, async move |this, cx| {
            let paired = cx
                .background_spawn(async move {
                    let key = vault.key().map_err(|e| client_core::ClientError::Unexpected(e.to_string()))?;
                    client_dial::pair(&runtime, &link, &key.for_pairing(pairing), Route::Any, &device)
                })
                .await;
            let _ = this.update_in(cx, |app, window, cx| {
                match paired {
                    Ok(hub) => {
                        app.hubs.keep(hub.clone());
                        crate::diagnostics::paired(&app.hubs, cx);
                        // Still followed for now if it can't be kept, and paired again next launch.
                        app.error = app.vault.save(&app.hubs).err().map(|e| e.to_string().into());
                        app.pairing = Pairing::Idle;
                        app.follow(hub, window, cx);
                    }
                    Err(e) => app.pairing = Pairing::Failed(format!("Couldn't pair: {e}").into()),
                }
                cx.notify();
            });
        });
        self.pairing = Pairing::Busy { hub, _task: task };
        cx.notify();
    }

    fn back_to_hub(&mut self, cx: &mut Context<Self>) {
        self.pairing = Pairing::Idle;
        if self.open.panel == Some(Panel::Pairing) {
            self.open.panel = None;
        }
        cx.notify();
    }

    pub(super) fn pairing_screen(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let insets = crate::safe_area::insets(window, cx);
        let back = self.followed().map(|followed| {
            let hub = followed.link.read(cx).paired().hub_name.clone();
            chrome::back(cx, |app, _, cx| app.back_to_hub(cx)).named("back-to-hub", format!("Back to {hub}"))
        });
        let header = chrome::header("Pair with a hub".into(), None, back.as_ref(), Vec::new(), window, cx);
        // Scrolls where there isn't room, as on an iPad on its side with the keyboard up, rather than spilling over the
        // header.
        let body = v_flex()
            .min_h_full()
            .pb(insets.effective().bottom + Space::Large.size())
            .px(Space::XLarge)
            .gap(Space::Large)
            .justify_center()
            .child(div().flex().justify_center().child(look::app_icon(AppIconStyle::Idle, AppIconSize::Px128, cx)))
            .child(self.instructions(window, cx));
        let body = div().id("pairing").flex_1().min_h_0().overflow_y_scroll().child(body);
        let screen = back.iter().fold(crate::safe_area::screen(window, cx), |screen, back| back.by_swiping(screen));
        screen.child(header).child(body).into_any_element()
    }

    fn instructions(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let busy = matches!(self.pairing, Pairing::Busy { .. });
        let colors = look::colors(cx);
        let pair = look::button("pair", ButtonKind::Main, TAPPED, if busy { "Pairing…" } else { "Pair" })
            .full_width()
            .waiting(busy)
            .on_click(cx.listener(|app, _, window, cx| {
                let url = app.link_input.read(cx).value().to_string();
                app.pair(&url, window, cx);
            }));
        let command = div()
            .px(Space::Medium)
            .py(Space::Small)
            .corners(Corner::Control)
            .bg(colors.inset)
            .typeset_code(window, cx)
            .text_center()
            .child("roundhouse device pair");
        v_flex()
            .gap(Space::Large)
            .child(div().typeset(Type::Body, window).text_center().text_color(colors.text_muted).child(
                "On the computer running your hub, run this, then scan the QR code it shows with the Camera app.",
            ))
            .child(command)
            .child(
                div()
                    .pt(Space::Large)
                    .typeset(Type::Body, window)
                    .text_color(colors.text_muted)
                    .child("Or paste the link it prints:"),
            )
            .child(look::field("pairing-link", &self.link_input, FieldKind::Boxed, TAPPED).off(busy))
            .child(pair)
            .child(self.pairing_status(window, cx))
            .into_any_element()
    }

    fn pairing_status(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx);
        let (id, text, color): (_, Option<SharedString>, _) = match &self.pairing {
            Pairing::Idle => ("pairing-status", None, colors.text_muted),
            Pairing::Busy { hub, .. } => {
                ("pairing-status", Some(format!("Pairing with {hub}…").into()), colors.text_muted)
            }
            Pairing::Failed(why) => ("pairing-failed", Some(why.clone()), colors.error),
        };
        div()
            .id(id)
            .min_h(look::RowSize::Regular.height(window))
            .typeset(Type::Detail, window)
            .text_center()
            .text_color(color)
            .when_some(text, ParentElement::child)
            .test_support()
    }
}
