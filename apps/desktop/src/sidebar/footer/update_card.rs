use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, Role, Stateful,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{AppIconSize, AppIconStyle, Hand as _, Typeset as _};

use super::download::Lights;
use super::update_details::{Details, Shown};
use crate::app::{AppView, BuildLine, UpdateQuestion, Updating};
use crate::waiting_line::waiting_line;

/// When installing would lose what's typed, the card asks first, as its title, in place of its button. Finishing an
/// update now stops agents, so that's a quiet button, and a dialog asks first.
pub(super) fn update_card(
    line: &BuildLine,
    app: &AppView,
    window: &Window,
    cx: &mut Context<AppView>,
) -> Option<AnyElement> {
    let question = app.update_question.as_ref().filter(|q| matches!(q, UpdateQuestion::Restart { .. }));
    if app.reconnecting_after_update() && !app.preparing_restart() && question.is_none() {
        let about = match app.hub_update(cx) {
            Some((update, release)) => updating_card(update.percent, release.as_deref(), window, cx),
            None => card_text("Updating hub", "Reconnecting", window, cx),
        };
        return Some(UpdateCard { about, details: None, action: None }.into_any_element());
    }
    let (about, action) = match line.update.as_ref()? {
        Updating::Ready { next } => ready_card(app, next, question, window, cx),
        Updating::Finishing { .. } => (finishing_card(window, cx), None),
        Updating::Hub { next, updating, problem, .. } => hub_card(next, *updating, problem.as_deref(), window, cx),
    };
    let details = Details::of(line);
    Some(UpdateCard { about, details, action }.into_any_element())
}

/// Its own component, since it keeps whether its details show and where it was last drawn.
#[derive(IntoElement)]
struct UpdateCard {
    about: Stateful<Div>,
    details: Option<Details>,
    action: Option<AnyElement>,
}

impl RenderOnce for UpdateCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = window.use_keyed_state("update-details-shown", cx, |_, _| Shown::default());
        let details = self.details.as_ref().and_then(|d| d.shown(shown.read(cx), window, cx));
        let mark = self.details.map(|_| Details::mark(&shown, window, cx));
        let card = look::card(look::CardKind::SidebarStatus, look::CardWidth::Fills)
            .id("update-card")
            .child(
                h_flex()
                    .items_start()
                    .gap(look::Space::Medium)
                    .child(look::app_icon(AppIconStyle::Working, AppIconSize::Px64, cx))
                    .child(self.about.flex_1())
                    .children(mark),
            )
            .when_some(self.action, ParentElement::child)
            .when_some(details, ParentElement::child);
        div()
            .w_full()
            .child(card)
            .on_prepaint(move |bounds, _, cx| shown.update(cx, |shown, _| shown.card_width = bounds.size.width))
    }
}

fn card_text(title: &str, detail: impl IntoElement, window: &Window, cx: &App) -> Stateful<Div> {
    v_flex()
        .id("update-about")
        .min_w_0()
        .child(div().typeset(look::Type::Body, window).emphasis().child(title.to_string()))
        .child(div().typeset(look::Type::Detail, window).text_color(look::colors(cx).text_muted).child(detail))
}

/// The hub is back, though all it can do yet is say how far it has got, if it knows.
fn updating_card(percent: Option<u8>, release: Option<&str>, window: &Window, cx: &App) -> Stateful<Div> {
    let hub = release.map_or("Roundhouse hub".to_owned(), |release| format!("Roundhouse hub {release}"));
    let Some(percent) = percent else { return card_text("Updating hub", hub, window, cx) };
    let doing = h_flex().justify_between().child(hub).child(format!("{percent}%"));
    let lights = gpui_kit::base::Progress::new("hub-updated")
        .value(f32::from(percent))
        .accessibility_label("Updating hub")
        .pt(look::Space::Small)
        .child(Lights(percent));
    card_text("Updating hub", doing, window, cx).child(lights)
}

/// The page it opens doesn't exist yet, so it opens nothing, as `docs/spec/updates.md` says.
fn whats_new(window: &Window, cx: &App) -> Stateful<Div> {
    div()
        .id("whats-new")
        .typeset(look::Type::Detail, window)
        .text_color(look::colors(cx).link)
        .hand()
        .hover(gpui_kit::Styled::underline)
        .child("What's new")
}

fn ready_card(
    app: &AppView,
    next: &str,
    question: Option<&UpdateQuestion>,
    window: &Window,
    cx: &mut Context<AppView>,
) -> (Stateful<Div>, Option<AnyElement>) {
    let title = question.map_or("Update ready", UpdateQuestion::title);
    let version = h_flex().gap(look::Space::XSmall).child(format!("Roundhouse {next} ·")).child(whats_new(window, cx));
    let about = card_text(title, version, window, cx);
    let size = look::ControlSize::Regular;
    let action = if let Some(question) = question {
        asking(question, "Keep working", "Restart", AppView::restart_to_update_anyway, window, cx)
    } else if let Some(progress) = app.restart_progress() {
        waiting_line(progress, cx)
            .id("preparing-restart")
            .role(Role::Status)
            .aria_label(progress)
            .h(size.height(window))
            .w_full()
            .justify_center()
            .typeset(size.text(), window)
            .text_color(look::colors(cx).text)
            .test_support()
            .into_any_element()
    } else {
        app.restart_button("restart-to-update", size, cx).full_width().into_any_element()
    };
    (about, Some(action))
}

fn hub_card(
    next: &str,
    updating: bool,
    problem: Option<&str>,
    window: &Window,
    cx: &mut Context<AppView>,
) -> (Stateful<Div>, Option<AnyElement>) {
    let version = format!("Roundhouse hub {next}");
    if updating {
        return (card_text("Updating hub", version, window, cx), None);
    }
    let about = card_text("Hub update ready", problem.map_or(version, str::to_owned), window, cx);
    let update = cx.listener(|t, _, _, cx| t.update_hub(cx));
    let button = look::button("update-hub", look::ButtonKind::Main, look::ControlSize::Regular, "Update hub")
        .full_width()
        .on_click(update)
        .into_any_element();
    (about, Some(button))
}

fn finishing_card(window: &Window, cx: &mut Context<AppView>) -> Stateful<Div> {
    // Under the text, and in line with it, past the button's own room.
    let now = h_flex().pt(look::Space::XSmall).ml(-look::ControlSize::Small.padding()).child(restart_now(cx));
    card_text("Finishing update", "Waiting on other work", window, cx).child(now)
}

fn asking(
    question: &UpdateQuestion,
    stay: &'static str,
    go: &'static str,
    go_ahead: fn(&mut AppView, &mut Context<AppView>),
    window: &Window,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let muted = look::colors(cx).text_muted;
    let stay = look::button("update-not-now", look::ButtonKind::Borderless, look::ControlSize::Regular, stay)
        .grows()
        .on_click(cx.listener(|t, _, _, cx| t.dismiss_update_question(cx)));
    let go = look::button("update-go-ahead", look::ButtonKind::Main, look::ControlSize::Regular, go)
        .grows()
        .on_click(cx.listener(move |t, _, _, cx| go_ahead(t, cx)));
    v_flex()
        .id("update-question")
        .gap(look::Space::Medium)
        .child(div().typeset(look::Type::Detail, window).text_color(muted).child(question.detail()))
        .child(h_flex().gap(look::Space::Small).child(stay).child(go))
        .test_support()
        .into_any_element()
}

fn restart_now(cx: &mut Context<AppView>) -> look::Button {
    let finish = cx.listener(|t, _, _, cx| t.offer_hub_restart(cx));
    look::button("finish-update", look::ButtonKind::Borderless, look::ControlSize::Small, "Restart now")
        .on_click(finish)
}
