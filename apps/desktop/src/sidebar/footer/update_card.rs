use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, Stateful,
    Styled as _, TestSupportExt as _, Window, div,
};
use look::{AppIconSize, AppIconStyle, Hand as _, Typeset as _};

use super::update_details::{Details, Shown};
use crate::app::{Agents, AppView, BuildLine, UpdateQuestion, UpdateTarget, Updating};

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
        let about = card_text("Updating hub", "Reconnecting", window, cx);
        return Some(UpdateCard { about, details: None, action: None }.into_any_element());
    }
    let (about, action) = match line.update.as_ref()? {
        Updating::Ready { next } => ready_card(app, next, question, window, cx),
        Updating::Finishing { agents, terminals, .. } => (finishing_card(*agents, *terminals, window, cx), None),
        Updating::Hub { target, updating, problem, .. } => hub_card(target, *updating, problem.as_deref(), window, cx),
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
    let action = if let Some(question) = question {
        asking(question, "Keep working", "Restart", AppView::restart_to_update_anyway, window, cx)
    } else {
        app.restart_button("restart-to-update", look::ControlSize::Regular, cx).full_width().into_any_element()
    };
    (about, Some(action))
}

fn hub_card(
    target: &UpdateTarget,
    updating: bool,
    problem: Option<&str>,
    window: &Window,
    cx: &mut Context<AppView>,
) -> (Stateful<Div>, Option<AnyElement>) {
    let version = format!("Roundhouse hub {}", target.version);
    if updating {
        return (card_text("Updating hub", version, window, cx), None);
    }
    let about = card_text("Hub update ready", problem.map_or(version, str::to_owned), window, cx);
    let target = target.clone();
    let update = cx.listener(move |t, _, _, cx| t.update_hub(&target, cx));
    let button = look::button("update-hub", look::ButtonKind::Main, look::ControlSize::Regular, "Update hub")
        .full_width()
        .on_click(update)
        .into_any_element();
    (about, Some(button))
}

fn finishing_card(agents: Agents, terminals: usize, window: &Window, cx: &mut Context<AppView>) -> Stateful<Div> {
    // Under the text, and in line with it, past the button's own room.
    let now = h_flex().pt(look::Space::XSmall).ml(-look::ControlSize::Small.padding()).child(restart_now(cx));
    card_text("Finishing update", waiting_on(agents, terminals), window, cx).child(now)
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

/// An agent waiting on you is said apart, since the update waits on you then and would read as stuck.
fn waiting_on(agents: Agents, terminals: usize) -> String {
    let working = match agents.working {
        0 => None,
        1 => Some("Waiting on 1 agent".to_string()),
        n => Some(format!("Waiting on {n} agents")),
    };
    let on_you = match (agents.waiting_on_you, working.is_some()) {
        (0, _) => None,
        (1, false) => Some("1 agent is waiting on you".to_string()),
        (n, false) => Some(format!("{n} agents are waiting on you")),
        (1, true) => Some("1 more is waiting on you".to_string()),
        (n, true) => Some(format!("{n} more are waiting on you")),
    };
    let open = match terminals {
        0 => None,
        1 => Some("1 terminal is open".to_string()),
        n => Some(format!("{n} terminals are open")),
    };
    let said: Vec<String> = [working, on_you, open].into_iter().flatten().collect();
    match said.as_slice() {
        [] => "Waiting on other work".to_string(),
        [one] => one.clone(),
        more => format!("{}.", more.join(". ")),
    }
}

fn restart_now(cx: &mut Context<AppView>) -> look::Button {
    let finish = cx.listener(|t, _, _, cx| t.offer_hub_restart(cx));
    look::button("finish-update", look::ButtonKind::Borderless, look::ControlSize::Small, "Restart now")
        .on_click(finish)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(working: usize, waiting_on_you: usize) -> String {
        waiting_on(Agents { working, waiting_on_you }, 0)
    }

    #[test]
    fn agents_at_work_are_what_it_waits_on() {
        assert_eq!(says(1, 0), "Waiting on 1 agent");
        assert_eq!(says(3, 0), "Waiting on 3 agents");
    }

    /// Such an agent never finishes by itself, so "Waiting on 1 agent" would have the update wait for good.
    #[test]
    fn an_agent_waiting_on_you_is_said_to_be() {
        assert_eq!(says(0, 1), "1 agent is waiting on you");
        assert_eq!(says(0, 2), "2 agents are waiting on you");
        assert_eq!(says(1, 1), "Waiting on 1 agent. 1 more is waiting on you.");
        assert_eq!(says(2, 3), "Waiting on 2 agents. 3 more are waiting on you.");
    }

    #[test]
    fn with_no_agents_it_waits_on_other_work() {
        assert_eq!(says(0, 0), "Waiting on other work");
    }

    /// A terminal never ends by itself, so the update would wait for good, with nothing to say what to close.
    #[test]
    fn the_terminals_restarting_would_end_are_said_to_be_open() {
        let (none, working) = (Agents::default(), Agents { working: 2, waiting_on_you: 1 });
        assert_eq!(waiting_on(none, 1), "1 terminal is open");
        assert_eq!(waiting_on(none, 3), "3 terminals are open");
        assert_eq!(waiting_on(working, 1), "Waiting on 2 agents. 1 more is waiting on you. 1 terminal is open.");
    }
}
