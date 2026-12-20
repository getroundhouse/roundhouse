use std::rc::Rc;

use client_core::records::WorkspacePullRequest;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, StyleRefinement,
    Styled as _, TestSupportExt as _, Window, div,
};
use look::{IconSizing as _, Sign, Typeset as _, Work};
use protocol::model::{Observed, PullRequestSaid, RepositoryUnseen, Standing};
use words::Action;

use super::words;
use crate::busy::Busy;
use crate::sides;
use crate::sides::AtTheTop;
use crate::warnings::{self, OpenGit, Warning};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup<'a> {
    /// It hasn't been looked up yet. Saying so, rather than offering to create one, keeps a workspace that has one from
    /// offering it.
    Looking,
    Found(Option<WorkspacePullRequest<'a>>),
    /// GitHub showed the default no repository there, and none was known before.
    Unseen(&'a RepositoryUnseen),
}

impl<'a> Lookup<'a> {
    /// A pull request known before still shows when GitHub doesn't show the repository, since it's still the
    /// workspace's.
    pub fn of(
        said: Observed<Option<WorkspacePullRequest<'a>>>,
        unseen: &'a Observed<Option<RepositoryUnseen>>,
    ) -> Self {
        let unseen = match unseen {
            Observed::Current { value } | Observed::AsOf { value, .. } => value.as_ref(),
            Observed::NotKnown | Observed::Unknown => None,
        };
        match (said, unseen) {
            (Observed::Current { value: Some(own) } | Observed::AsOf { value: Some(own), .. }, _) => {
                Lookup::Found(Some(own))
            }
            (_, Some(unseen)) => Lookup::Unseen(unseen),
            (Observed::Current { value: None } | Observed::AsOf { value: None, .. }, None) => Lookup::Found(None),
            (Observed::NotKnown | Observed::Unknown, None) => Lookup::Looking,
        }
    }

    pub fn pull_request(&self) -> Option<&'a PullRequestSaid> {
        match self {
            Lookup::Looking | Lookup::Unseen(_) => None,
            Lookup::Found(own) => own.as_ref().map(|found| &found.own.pull_request),
        }
    }

    pub fn standing(&self) -> Option<Standing> {
        match self {
            Lookup::Looking | Lookup::Unseen(_) => None,
            Lookup::Found(None) => Some(Standing::NoPullRequest),
            Lookup::Found(Some(found)) => {
                let checks = match &found.detail {
                    Observed::Current { value } | Observed::AsOf { value, .. } => value.checks.as_ref(),
                    Observed::NotKnown | Observed::Unknown => None,
                };
                Some(Standing::of(&found.own.pull_request.summary, found.own.local, checks))
            }
        }
    }

    pub fn work(&self) -> Work {
        match self {
            Lookup::Looking | Lookup::Unseen(_) => client_ui::work_not_known(),
            Lookup::Found(_) => client_ui::work(self.pull_request()),
        }
    }
}

/// `busy` greys out Archive, as every button that archives is while the app is making, archiving or restoring a
/// workspace. In its place the bar says what the workspace is `doing`, such as `Archiving…`.
pub fn bar(
    lookup: &Lookup<'_>,
    busy: &Busy,
    doing: Option<&'static str>,
    on_action: impl Fn(&Action, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let work = lookup.work();
    let colors = look::colors(cx);
    let on_action: OnAction = Rc::new(on_action);
    let row = look::bar(look::BarKind::Words, look::BarSize::Regular)
        .id("pull-request-bar")
        .clear(gpui_kit::px(0.0), sides::clearance(AtTheTop::RightSidebar, window, cx).end)
        .of_work(work);
    if let Lookup::Unseen(unseen) = lookup {
        let open_git = on_action.clone();
        let words = unseen_words(unseen, Rc::new(move |window, cx| open_git(&Action::OpenGit, window, cx)), window, cx);
        return row
            .child(div().flex_1().min_w_0().child(words))
            .child(action_button(Action::OpenGit, work, (busy, doing), on_action))
            .into_any_element();
    }
    let Some(standing) = lookup.standing() else {
        return row
            .child(
                div()
                    .typeset(look::Type::Body, window)
                    .text_color(colors.text_faint)
                    .child("Looking for its pull request…"),
            )
            .into_any_element();
    };
    let pr = lookup.pull_request();
    let title = client_core::standing::title(standing, pr.map(|pr| pr.summary.base_branch.as_str()));
    let sign = client_ui::sign(standing);
    let text = if pr.is_some() { Sign::words(sign, work, colors) } else { colors.text_muted };
    let words = div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(title);
    let title = h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::XSmall)
        .typeset(look::Type::Body, window)
        .emphasis()
        .text_color(text)
        .children(sign.map(|sign| signed(sign, work, window, cx)))
        .child(words);
    row.child(giving_way(pr.map(|pr| number(pr, work, window)), title))
        .children(words::action(standing).map(|action| action_button(action, work, (busy, doing), on_action)))
        .into_any_element()
}

type OnAction = Rc<dyn Fn(&Action, &mut Window, &mut App)>;

fn unseen_words(unseen: &RepositoryUnseen, open_git: OpenGit, window: &Window, cx: &App) -> AnyElement {
    let warnings = vec![Warning::unseen(unseen)];
    let words = h_flex()
        .id("pull-request-unseen")
        .gap(look::Space::XSmall)
        .typeset(look::Type::Body, window)
        .emphasis()
        .text_color(look::colors(cx).warning)
        .child(warnings::sign(window, cx))
        .child(
            div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child("Can't see its pull request"),
        )
        .test_support();
    look::hover_card_with_a_button("pull-request-unseen-card")
        .anchor(Anchor::TopLeft)
        .trigger_style(StyleRefinement::default().min_w_0().overflow_hidden())
        .trigger(words)
        .content(move |_, window, cx| warnings::card(&warnings, &open_git, window, cx))
        .into_any_element()
}

/// As the bar narrows, the title gives way, then the number, rather than push the action under Windows' window
/// buttons. They're laid out from the right and wrap, so the number goes onto a line the bar's height hides.
fn giving_way(number: Option<AnyElement>, title: Div) -> impl IntoElement {
    let filling = |child: AnyElement| div().h_full().flex().items_center().child(child);
    let title = filling(title.into_any_element()).flex_1().min_w_0();
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_row_reverse()
        .flex_wrap()
        .overflow_hidden()
        .gap(look::Space::Small)
        .child(title)
        .children(number.map(filling))
}

/// Nothing while it can't be seen, since the workspace's name has the warning's sign beside it then.
pub fn controls(
    lookup: &Lookup<'_>,
    busy: &Busy,
    doing: Option<&'static str>,
    on_action: impl Fn(&Action, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let standing = lookup.standing()?;
    let work = lookup.work();
    let pr = lookup.pull_request();
    let sign = pr.and(client_ui::sign(standing));
    let controls = h_flex()
        .id("pull-request-controls")
        .gap(look::Space::Small)
        .children(sign.map(|sign| signed(sign, work, window, cx)))
        .children(pr.map(|pr| number(pr, work, window)))
        .children(words::action(standing).map(|action| action_button(action, work, (busy, doing), Rc::new(on_action))));
    Some(controls.into_any_element())
}

fn signed(sign: Sign, work: Work, window: &Window, cx: &App) -> Icon {
    let size = look::ControlSize::Regular;
    Icon::new(sign.icon())
        .text_color(sign.color(work, look::colors(cx)))
        .sized(size.icon_with_words(), window)
        .flex_none()
}

fn number(pr: &PullRequestSaid, work: Work, window: &Window) -> AnyElement {
    let about = &pr.summary.about;
    let url = about.url.clone();
    let size = look::ControlSize::Regular;
    look::button("pull-request", look::ButtonKind::Outlined, size, format!("#{}", pr.number.get()))
        .of_work(work)
        .tooltip(about.title.clone())
        .after(Icon::new(Lucide::ArrowUpRight).sized(size.icon_with_words(), window))
        .on_click(move |_, _, cx| cx.open_url(&url))
        .into_any_element()
}

/// One with no colour set is the theme's main button.
fn action_button(
    action: Action,
    work: Work,
    (busy, doing): (&Busy, Option<&'static str>),
    on_action: OnAction,
) -> AnyElement {
    // Greyed out while the app is making, archiving or restoring a workspace, so it can't be pressed twice, and while
    // this one is on its way out, whoever asked.
    let doing = doing.filter(|_| action == Action::Archive);
    let disabled = action == Action::Archive && (!busy.is_free() || doing.is_some());
    let label = doing.unwrap_or(action.label());
    look::button("pull-request-action", look::ButtonKind::Main, look::ControlSize::Regular, label)
        .of_work(work)
        .off(disabled)
        .on_click(move |_, window, cx| on_action(&action, window, cx))
        .into_any_element()
}
