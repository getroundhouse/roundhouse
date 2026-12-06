use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, Stateful,
    Styled as _, TestSupportExt as _, Window, div,
};
use look::{AppIconSize, AppIconStyle};
use look::{Hand as _, Typeset as _};

use super::update_details::{Details, Shown};
use crate::app::{Agents, AppView, BuildLine, UpdateQuestion, Updating};

/// When installing would lose what's typed, the card asks first, as its title, in place of its button. Finishing an
/// update now stops agents, so that's a quiet button, and a dialog asks first.
pub(super) fn update_card(
    line: &BuildLine,
    question: Option<&UpdateQuestion>,
    cx: &mut Context<AppView>,
) -> Option<AnyElement> {
    let (about, action) = match line.update.as_ref()? {
        Updating::Ready { next } => {
            ready_card(next, question.filter(|q| matches!(q, UpdateQuestion::Restart { .. })), cx)
        }
        Updating::Finishing { agents, terminals, .. } => (finishing_card(*agents, *terminals, cx), None),
        Updating::Hub { next, updating, problem, .. } => hub_card(next, *updating, problem.as_deref(), cx),
    };
    let details = Details::of(line)?;
    Some(UpdateCard { about, details, action }.into_any_element())
}

/// Its own component, since it keeps whether its details show and where it was last drawn.
#[derive(IntoElement)]
struct UpdateCard {
    about: Stateful<Div>,
    details: Details,
    action: Option<AnyElement>,
}

impl RenderOnce for UpdateCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = window.use_keyed_state("update-details-shown", cx, |_, _| Shown::default());
        let details = self.details.shown(shown.read(cx), cx);
        let mark = Details::mark(&shown, cx);
        let card = look::card(look::CardKind::InPlace, look::CardWidth::Fills)
            .id("update-card")
            .child(
                h_flex()
                    .items_start()
                    .gap(look::Space::Medium)
                    .child(look::app_icon(AppIconStyle::Working, AppIconSize::Px64, cx))
                    .child(self.about.flex_1())
                    .child(mark),
            )
            .when_some(self.action, ParentElement::child)
            .when_some(details, ParentElement::child);
        div()
            .w_full()
            .child(card)
            .on_prepaint(move |bounds, _, cx| shown.update(cx, |shown, _| shown.card_width = bounds.size.width))
    }
}

fn card_text(title: &str, detail: impl IntoElement, cx: &App) -> Stateful<Div> {
    v_flex()
        .id("update-about")
        .min_w_0()
        .child(div().typeset(look::Type::Body).emphasis().child(title.to_string()))
        .child(div().typeset(look::Type::Detail).text_color(look::colors(cx).text_muted).child(detail))
}

/// The page it opens doesn't exist yet, so it opens nothing, as `docs/spec/updates/update-card.md` says.
fn whats_new(cx: &App) -> impl IntoElement {
    div()
        .id("whats-new")
        .typeset(look::Type::Detail)
        .text_color(look::colors(cx).link)
        .hand()
        .hover(gpui_kit::Styled::underline)
        .child("What's new")
        .test_support()
}

fn ready_card(
    next: &str,
    question: Option<&UpdateQuestion>,
    cx: &mut Context<AppView>,
) -> (Stateful<Div>, Option<AnyElement>) {
    let (title, version) = ready_words(next, question);
    let version = h_flex().gap(look::Space::XSmall).child(version).child(whats_new(cx));
    let about = card_text(title, version, cx);
    let action = if let Some(question) = question {
        asking(question, "Keep working", "Restart", AppView::restart_to_update_anyway, cx)
    } else {
        let restart = cx.listener(|t, _, _, cx| t.restart_to_update(cx));
        look::button("restart-to-update", look::ButtonKind::Main, look::ControlSize::Regular, "Restart to update")
            .full_width()
            .on_click(restart)
            .into_any_element()
    };
    (about, Some(action))
}

fn hub_card(
    next: &str,
    updating: bool,
    problem: Option<&str>,
    cx: &mut Context<AppView>,
) -> (Stateful<Div>, Option<AnyElement>) {
    let (title, says) = hub_card_says(next, updating, problem);
    let about = card_text(title, says, cx);
    if updating {
        return (about, None);
    }
    let update = cx.listener(|t, _, _, cx| t.update_hub(cx));
    let button = look::button("update-hub", look::ButtonKind::Main, look::ControlSize::Regular, "Update hub")
        .full_width()
        .on_click(update)
        .into_any_element();
    (about, Some(button))
}

/// The hub's card's title, and what it says under it: the release it's updating to, or why its update didn't go
/// ahead in the release's place.
fn hub_card_says(next: &str, updating: bool, problem: Option<&str>) -> (&'static str, String) {
    let version = format!("Roundhouse hub {next}");
    if updating {
        return ("Updating hub", version);
    }
    ("Hub update ready", problem.map_or(version, str::to_owned))
}

fn finishing_card(agents: Agents, terminals: usize, cx: &mut Context<AppView>) -> Stateful<Div> {
    // Under the text, and in line with it, past the button's own room.
    let now = h_flex().pt(look::Space::XSmall).ml(-look::ControlSize::Small.padding()).child(restart_now(cx));
    let (title, waiting) = finishing_words(agents, terminals);
    card_text(title, waiting, cx).child(now)
}

fn asking(
    question: &UpdateQuestion,
    stay: &'static str,
    go: &'static str,
    go_ahead: fn(&mut AppView, &mut Context<AppView>),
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
        .child(div().typeset(look::Type::Detail).text_color(muted).child(question.detail()))
        .child(h_flex().gap(look::Space::Small).child(stay).child(go))
        .test_support()
        .into_any_element()
}

/// The card's title, and what it says before `What's new`, once an update is downloaded. The title asks when
/// restarting would lose something.
fn ready_words(next: &str, question: Option<&UpdateQuestion>) -> (&'static str, String) {
    (question.map_or("Update ready", UpdateQuestion::title), format!("Roundhouse {next} ·"))
}

/// The card's title, and what the update is waiting on, while it finishes.
fn finishing_words(agents: Agents, terminals: usize) -> (&'static str, String) {
    ("Finishing update", waiting_on(agents, terminals))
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

    #[spec_link::spec(
        "updates/updating-a-hub.md",
        "the-app-shows-the-hub-s-update-as-a-card-at-the-bottom-of-the-sidebar-as-it-shows-the-app-s-update"
    )]
    #[test]
    fn the_hub_s_card_says_its_release_or_why_its_update_didn_t_go_ahead() {
        let ready = hub_card_says("0.1.9", false, None);
        let updating = hub_card_says("0.1.9", true, None);
        let refused = hub_card_says("0.1.9", false, Some("offline"));

        assert_eq!(ready, ("Hub update ready", "Roundhouse hub 0.1.9".to_string()));
        assert_eq!(updating, ("Updating hub", "Roundhouse hub 0.1.9".to_string()));
        assert_eq!(refused, ("Hub update ready", "offline".to_string()), "in the release's place");
    }

    #[spec_link::spec(
        "updates/update-card.md",
        "a-hub-from-a-release-whose-agents-stop-when-it-restarts-waits-for-them-to-finish"
    )]
    #[test]
    fn agents_at_work_are_what_it_waits_on() {
        assert_eq!(says(1, 0), "Waiting on 1 agent");
        assert_eq!(says(3, 0), "Waiting on 3 agents");
    }

    /// Such an agent never finishes by itself, so "Waiting on 1 agent" would have the update wait for good.
    #[spec_link::spec(
        "updates/update-card.md",
        "a-hub-from-a-release-whose-agents-stop-when-it-restarts-waits-for-them-to-finish"
    )]
    #[test]
    fn an_agent_waiting_on_you_is_said_to_be() {
        assert_eq!(says(0, 1), "1 agent is waiting on you");
        assert_eq!(says(0, 2), "2 agents are waiting on you");
        assert_eq!(says(1, 1), "Waiting on 1 agent. 1 more is waiting on you.");
        assert_eq!(says(2, 3), "Waiting on 2 agents. 3 more are waiting on you.");
    }

    #[spec_link::spec(
        "updates/update-card.md",
        "once-the-app-has-updated-the-card-says-finishing-update-only-while-its-hub-waits-to-restart"
    )]
    #[test]
    fn with_no_agents_it_waits_on_other_work() {
        assert_eq!(says(0, 0), "Waiting on other work");
    }

    /// A terminal never ends by itself, so the update would wait for good, with nothing to say what to close.
    #[spec_link::spec(
        "updates/update-card.md",
        "a-hub-from-a-release-whose-agents-stop-when-it-restarts-waits-for-them-to-finish"
    )]
    #[test]
    fn the_terminals_restarting_would_end_are_said_to_be_open() {
        let (none, working) = (Agents::default(), Agents { working: 2, waiting_on_you: 1 });
        assert_eq!(waiting_on(none, 1), "1 terminal is open");
        assert_eq!(waiting_on(none, 3), "3 terminals are open");
        assert_eq!(waiting_on(working, 1), "Waiting on 2 agents. 1 more is waiting on you. 1 terminal is open.");
    }

    #[spec_link::spec(
        "updates/update-card.md",
        "once-an-update-is-downloaded-the-card-says-update-ready-and-restart-to-update-installs-it"
    )]
    #[test]
    fn a_downloaded_update_says_it_s_ready_and_names_its_version() {
        let asking = UpdateQuestion::Restart { chats: 0, comments: 1 };

        assert_eq!(ready_words("1.0.1", None), ("Update ready", "Roundhouse 1.0.1 ·".to_string()));
        assert_eq!(ready_words("1.0.1", Some(&asking)).0, "Restart to update?", "asking first");
    }

    #[spec_link::spec(
        "updates/update-card.md",
        "once-the-app-has-updated-the-card-says-finishing-update-only-while-its-hub-waits-to-restart"
    )]
    #[test]
    fn an_update_finishing_says_so_and_what_it_waits_on() {
        let one = Agents { working: 1, waiting_on_you: 0 };

        assert_eq!(finishing_words(Agents::default(), 0), ("Finishing update", "Waiting on other work".to_string()));
        assert_eq!(finishing_words(one, 0).1, "Waiting on 1 agent");
    }
}
