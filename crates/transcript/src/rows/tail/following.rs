//! A follow's line at the chat's end. One told by its task, which an older worker's wait tool started, is drawn as that
//! wait was, since its agent hears of it as it did.

use std::rc::Rc;

use client_ui::references::{self, PullRequestChip};
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div,
};
use look::TaskRing;
use protocol::model::{Follow, FollowOf, PullRequestNumber, ToldBy};

use super::background::{BackgroundLine, Said, ring, wait_line};
use super::clipped;
use crate::rows::Shared;
use crate::rows::line::set_apart;
use crate::texts::Of;
use crate::transcript::OpenFollow;

/// How readily where it stands shrinks, against 1 for its chips, so it's cut off before a chip gives way, as a call
/// line's summary is.
const STANDS_GIVES_WAY: f32 = 1000.0;

/// What pointing at its line says.
const FOLLOWS_UNTIL: &str = "Until it reaches what it follows until, telling the agent of each problem once";

type OnStop = Rc<dyn Fn(&mut App)>;

/// A follow's line, with the ring a monitor has, held still, since nothing runs for it here: "Following", what it
/// follows by its chips, where it stands, and Stop. `key` is what tests find it by.
pub fn follow_line(key: impl Into<SharedString>, stands: impl Into<SharedString>) -> FollowLine {
    FollowLine { key: key.into(), chips: Vec::new(), stands: stands.into(), label: None, on_stop: None }
}

#[derive(IntoElement)]
#[must_use]
pub struct FollowLine {
    key: SharedString,
    chips: Vec<AnyElement>,
    stands: SharedString,
    label: Option<SharedString>,
    on_stop: Option<OnStop>,
}

impl FollowLine {
    /// It gives way once where it stands has.
    pub fn chip(mut self, chip: look::Chip) -> Self {
        self.chips.push(chip.gives_way().into_any_element());
        self
    }

    /// A pull request it follows, as a reply's link to it is drawn, which gives way as a chip does.
    pub(super) fn pull_request(mut self, chip: PullRequestChip<Of>) -> Self {
        self.chips.push(chip.on_a_line().into_any_element());
        self
    }

    /// What an assistive app calls it, when it isn't "Following" and where it stands.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What Stop does. Without it, Stop does nothing.
    pub fn on_stop(mut self, stop: impl Fn(&mut App) + 'static) -> Self {
        self.on_stop = Some(Rc::new(stop));
        self
    }
}

impl RenderOnce for FollowLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_line(window, cx)
    }
}

impl FollowLine {
    pub(crate) fn into_line(self, window: &Window, cx: &App) -> BackgroundLine {
        let Self { key, chips, stands, label, on_stop } = self;
        let label = label.map_or_else(|| format!("Following, {stands}"), String::from);
        let words =
            h_flex().min_w_0().gap(look::Space::Small).child(div().flex_none().child("Following")).children(chips);
        // In a compact layout, where it stands starts the row under its chips, whole, rather than cut off for them.
        let said = match (stands.is_empty(), look::Width::of(window)) {
            (true, _) => Said { words, label, under: None },
            (false, look::Width::Compact) => {
                let stands = set_apart(&stands, true);
                Said { words, label, under: Some(div().min_w_0().whitespace_normal().child(stands)) }
            }
            (false, look::Width::Regular | look::Width::Wide) => {
                let stands = clipped(set_apart(&stands, false)).min_w_0().flex_shrink(STANDS_GIVES_WAY);
                Said { words: words.child(stands), label, under: None }
            }
        };
        let stop = look::button(
            ElementId::Name(format!("follow-stop/{key}").into()),
            look::ButtonKind::Outlined,
            look::ControlSize::Small,
            "Stop",
        )
        .tooltip("Stop following, and tell the agent")
        .when_some(on_stop, |stop, on_stop| {
            stop.on_click(move |_, _, cx| {
                // The line under it would take the click too.
                cx.stop_propagation();
                on_stop(cx);
            })
        });
        let ring = ring(TaskRing::Watching, cx);
        BackgroundLine {
            key: ("follow", key),
            lead: ring,
            said,
            pointed_at: FOLLOWS_UNTIL,
            button: Some(stop.into_any_element()),
        }
    }
}

pub(super) fn line(open: &OpenFollow, shared: &Shared, window: &Window, cx: &App) -> BackgroundLine {
    let OpenFollow { follow, read, destination } = open;
    if let Some((chip, stage)) = destination {
        if matches!(follow.of, FollowOf::Chat { .. }) {
            let id = ElementId::Name(format!("follow-chat/{}", follow.id).into());
            let line = follow_line(follow.id.as_str().to_owned(), "")
                .chip(shared.chip(chip, id))
                .accessibility_label(format!("Following {}", chip.name()));
            let mut line = stops(line, follow, shared).into_line(window, cx);
            line.pointed_at = "Stop following to stop hearing about this chat";
            return line;
        }
        let label = format!("Following the start of {}, {stage}", chip.name());
        let id = ElementId::Name(format!("follow-workspace/{}", follow.id).into());
        let line =
            follow_line(follow.id.as_str().to_string(), *stage).chip(shared.chip(chip, id)).accessibility_label(label);
        let mut line = stops(line, follow, shared).into_line(window, cx);
        line.pointed_at = "Until the new agent gets the prompt";
        return line;
    }
    let FollowOf::PullRequests(of) = &follow.of else {
        // One a newer hub follows says only that it follows.
        return stops(follow_line(follow.id.as_str().to_string(), "").accessibility_label("Following"), follow, shared)
            .into_line(window, cx);
    };
    match follow.told_by {
        ToldBy::Task => wait_line(open, of, shared, cx),
        // One a newer hub tells some other way is drawn as one it follows through the queue, since neither has a task.
        ToldBy::Queue | ToldBy::Unknown => {
            let stands = client_core::follows::stands(of, read.as_ref());
            let followed = of.followed();
            let label = format!("Following {}, {stands}", PullRequestNumber::named(&followed));
            let line =
                stops(follow_line(follow.id.as_str().to_string(), stands).accessibility_label(label), follow, shared);
            let key = follow.id.as_str();
            let chip = |number: PullRequestNumber| {
                let name = format!("#{}/follow/{key}", number.get());
                references::pull_request(number, name, &shared.references, Of::Tail)
            };
            followed.into_iter().fold(line, |line, number| line.pull_request(chip(number))).into_line(window, cx)
        }
    }
}

/// Its Stop ends `follow`, told as it's told.
fn stops(line: FollowLine, follow: &Follow, shared: &Shared) -> FollowLine {
    let (this, id, told_by) = (shared.this.clone(), follow.id.clone(), follow.told_by);
    line.on_stop(move |cx| {
        let _ = this.update(cx, |t, cx| t.stop_following(id.clone(), told_by, cx));
    })
}

/// One chip per follow so the count, including the overflow, always counts follows. A failing PR in a stack takes
/// precedence over the first requested PR. A failed refresh doesn't assert a stale failure.
pub(super) fn preview(open: &OpenFollow, shared: &Shared) -> Option<super::FollowChip> {
    if let Some((chip, _)) = &open.destination {
        let id = ElementId::Name(format!("follow-preview/{}", open.follow.id).into());
        let (chip, go, moving) = (chip.clone(), shared.go_to(), shared.moving.clone());
        return Some(super::FollowChip {
            chip: Box::new(move || chip.chip(id.clone(), go.clone()).marks_painted_by(&moving).into_any_element()),
            failure: None,
        });
    }
    let FollowOf::PullRequests(of) = &open.follow.of else { return None };
    let failed = open.read.as_ref().filter(|read| read.read_error.is_none()).and_then(|read| {
        read.pull_requests.iter().find_map(|pr| {
            let failed = of.until.failed_checks(pr);
            (!failed.is_empty()).then(|| (pr.number, format!("{} failed", failed.join(", "))))
        })
    });
    let (number, failure) = match failed {
        Some((number, words)) => (number, Some(words)),
        None => (of.followed().into_iter().next()?, None),
    };
    let name = format!("#{}/follow/{}", number.get(), open.follow.id);
    let references = shared.references.clone();
    Some(super::FollowChip {
        chip: Box::new(move || {
            references::pull_request(number, name.clone(), &references, Of::Tail).into_any_element()
        }),
        failure,
    })
}
