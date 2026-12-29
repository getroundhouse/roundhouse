//! The authentication column owns the browser request. The row keeps the server's name and destination.

use client_ui::mcp_sign_in::{self, Action, Setup};
use gpui_kit::base::Popover;
use gpui_kit::{Anchor, AnyElement, App, IntoElement as _, Window};
use look::{ControlSize, Space};
use protocol::model::{ToolServer, ToolServerAuth, ToolSignInId, ToolSignInStatus};

use super::super::account_row::{self, Detail, Tone};
use super::Drawing;
use crate::tool_sign_in::{SignInTo, Stands, UnderWay};

fn setup(to: &SignInTo) -> Option<Setup> {
    match to {
        SignInTo::New(_) => Some(Setup::Add),
        SignInTo::Edited(_) => Some(Setup::Edit),
        SignInTo::Again { .. } => None,
    }
}

pub(super) fn pending_menu(drawing: &Drawing<'_>, under: &UnderWay, name: &str) -> AnyElement {
    let host = match under.stands() {
        Stands::Waiting(waiting) => Some(waiting.host().to_owned()),
        _ => None,
    };
    let setup = setup(under.to());
    let id = format!("mcp-more-{}", under.to().server_id()).into();
    let kept = drawing.kept.clone();
    let attempt = under.id().clone();
    account_row::menu(id, name, false, move |menu, _, _| {
        let (page, id) = (kept.clone(), attempt.clone());
        let menu = mcp_sign_in::pending_menu(menu, host.as_deref(), setup.is_some(), move |window, cx| {
            page.update(cx, |page, cx| page.back_to_setup(&id, window, cx));
        });
        let Some(setup) = setup else { return menu };
        let (page, id) = (kept.clone(), attempt.clone());
        menu.row(mcp_sign_in::discard(setup, move |_, cx| page.update(cx, |page, cx| page.discard(&id, cx))))
    })
}

fn blocked(drawing: &Drawing<'_>, cx: &App) -> bool {
    !drawing.can_ask(cx) || drawing.kept.read(cx).signing_in.read(cx).blocking(&drawing.project.id).is_some()
}

pub(super) fn detail(
    drawing: &Drawing<'_>,
    under: &UnderWay,
    server: Option<&ToolServer>,
    window: &Window,
    cx: &App,
) -> Detail {
    let size = if drawing.columns.is_some() { ControlSize::Regular } else { ControlSize::Small };
    let id = under.id().clone();
    let name = server.map_or_else(|| under.to().name(), |s| s.name.to_string().into());
    let works = server.is_some_and(|s| matches!(s.auth, ToolServerAuth::SignIn { status: ToolSignInStatus::Works }));
    let issue = match under.stands() {
        Stands::Starting(_) => return Detail::Beside("Starting sign-in…".into(), Tone::Plain),
        Stands::Finishing(_) => return Detail::Beside("Finishing sign-in…".into(), Tone::Plain),
        Stands::Waiting(waiting) => {
            let signing = drawing.kept.read(cx).signing_in.clone();
            return Detail::Control(mcp_sign_in::reopen(waiting.host(), size, window, cx, move |cx| {
                signing.update(cx, |s, cx| s.open_page(&id, cx));
            }));
        }
        Stands::TimedOut if !works => {
            let retry = reaction(drawing, id, Action::Retry);
            let button = mcp_sign_in::retry(&name, size, window, cx)
                .off(blocked(drawing, cx))
                .on_click(move |_, window, cx| retry(window, cx));
            return Detail::Control(button.into_any_element());
        }
        Stands::TimedOut if matches!(under.to(), SignInTo::Edited(_)) => Issue {
            reason: "Changes weren’t saved",
            advice: format!("Sign-in timed out. {name} still uses its previous settings."),
            action: Action::Retry,
        },
        Stands::Permissions(why) => {
            Issue { reason: "Check permissions", advice: why.clone(), action: Action::Permissions }
        }
        Stands::TimedOut => Issue {
            reason: "New sign-in timed out",
            advice: format!("{name} is still using the previous account."),
            action: Action::Retry,
        },
        Stands::Review(why) => Issue { reason: "Review OAuth settings", advice: why.clone(), action: Action::Review },
        Stands::NoWay(why) => Issue { reason: "Can’t sign in", advice: why.why().to_owned(), action: Action::Edit },
        Stands::Failed(why) => Issue { reason: "Sign-in failed", advice: why.clone(), action: Action::Retry },
    };
    let label = if works {
        "Signed in"
    } else if matches!(issue.action, Action::Retry) {
        "Sign-in failed"
    } else {
        "Review settings"
    };
    let warning = issue.popover(drawing, under, &name, window, cx);
    Detail::Control(mcp_sign_in::with_warning(label, size, warning, window, cx))
}

struct Issue {
    reason: &'static str,
    advice: String,
    action: Action,
}

impl Issue {
    fn popover(self, drawing: &Drawing<'_>, under: &UnderWay, name: &str, window: &Window, cx: &App) -> Popover {
        let kept = drawing.kept.clone();
        let id = under.id().clone();
        let setup = setup(under.to());
        let recover = reaction(drawing, id.clone(), self.action);
        let off = blocked(drawing, cx);
        Popover::new(format!("mcp-details-{id}"))
            .anchor(Anchor::TopRight)
            .offset(Space::XSmall.size())
            .trigger(mcp_sign_in::details(name, window, cx))
            .content(move |_, _, cx| {
                let close = cx.weak_entity();
                let done = close.clone();
                let dismiss = mcp_sign_in::dismiss(setup).on_click(move |_, window, cx| {
                    let _ = close.update(cx, |state, cx| state.dismiss(window, cx));
                    if !matches!(setup, Some(Setup::Add)) {
                        kept.update(cx, |page, cx| page.discard(&id, cx));
                    }
                });
                let action = self.action.button().off(off).on_click(move |_, window, cx| {
                    let _ = done.update(cx, |state, cx| state.dismiss(window, cx));
                    recover(window, cx);
                });
                mcp_sign_in::recovery(self.reason, self.advice, dismiss, action)
            })
    }
}

fn reaction(drawing: &Drawing<'_>, id: ToolSignInId, action: Action) -> impl Fn(&mut Window, &mut App) + use<> {
    let kept = drawing.kept.clone();
    move |window, cx| kept.update(cx, |page, cx| page.recover(&id, action, window, cx))
}
