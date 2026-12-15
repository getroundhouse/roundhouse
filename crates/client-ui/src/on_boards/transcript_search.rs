use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, HighlightStyle, IntoElement, ParentElement, RenderOnce, Styled as _, StyledText, Window, div,
    px, relative,
};
use look::on_boards::Undecided;
use look::{
    ButtonKind, ControlSize, Corner, IconSize, IconSizing as _, Lined as _, ListRow, RowSize, Shaped as _, Signal,
    Size, Space, Type, Typeset as _, Work,
};

#[derive(Clone, Copy)]
pub enum PreviewMatch {
    Newest,
    Older,
}

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;

struct Group {
    title: &'static str,
    branch: &'static str,
    work: Option<Work>,
    count: u64,
    age_ms: i64,
}

const SELECTED: Group = Group {
    title: "Keep the selected file in view when the sidebar reloads",
    branch: "cottonwood-2/preserve-selection-on-sidebar-refresh",
    work: Some(Work::Open),
    count: 2,
    age_ms: 12 * MINUTE_MS,
};

const GROUPS: &[Group] = &[
    SELECTED,
    Group {
        title: "Restore sidebar folders on reconnect",
        branch: "chestnut-3/start",
        work: Some(Work::NoPr),
        count: 3,
        age_ms: 3 * HOUR_MS,
    },
    Group {
        title: "New workspace setup logs",
        branch: "cedar/setup-log-history",
        work: Some(Work::Open),
        count: 1,
        age_ms: DAY_MS,
    },
    Group {
        title: "Show PR state in the sidebar",
        branch: "sidebar-pr-state",
        work: Some(Work::Open),
        count: 2,
        age_ms: 8 * DAY_MS,
    },
    Group { title: "Keep merged pull requests visible", branch: "sidebar", work: None, count: 1, age_ms: 124 * DAY_MS },
];

pub fn transcript_matches() -> Undecided {
    Undecided::new(|window, cx| matches(window, cx).w_full().into_any_element())
}

fn matches(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    v_flex()
        .bg(colors.over)
        .text_color(colors.text)
        .p(Space::Small)
        .line_right(cx)
        .children(GROUPS.iter().enumerate().map(|(i, group)| group.row(i, window, cx)))
}

impl Group {
    fn row(&self, index: usize, window: &Window, cx: &App) -> ListRow {
        let icon = |name| Icon::new(name).sized(IconSize::Regular, window).text_color(look::colors(cx).text_muted);
        let mark = match self.work {
            Some(work) => look::mark(Signal::Idle, work, Size::Inline, cx).into_any_element(),
            None => {
                h_flex().w(Size::Inline.width(window)).justify_center().child(icon(Lucide::Archive)).into_any_element()
            }
        };
        let title = h_flex()
            .gap(Space::Small)
            .child(mark)
            .child(div().min_w_0().flex_1().truncate().emphasis().child(self.title));
        let origin = detail(window, cx).flex_1().min_w_0().truncate().child(format!("roundhouse  /  {}", self.branch));
        let info = h_flex().gap(Space::Small).child(origin);
        let count = h_flex()
            .flex_none()
            .gap(Space::Small)
            .child(icon(Lucide::MessagesSquare))
            .child(detail(window, cx).child(self.count.to_string()));
        let now = look::now_ms(cx);
        let age = detail(window, cx).flex_none().child(look::ago(now - self.age_ms, now));
        look::list_row(("palette-choice", index), RowSize::Regular)
            .chosen(index == 0)
            .wraps()
            .child(v_flex().min_w_0().flex_1().gap(Space::XSmall).child(title.child(count)).child(info.child(age)))
    }
}

fn detail(window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted)
}

/// The gallery supplies the dialog around the two result panes.
#[derive(IntoElement)]
pub struct TranscriptResults {
    dialog: Div,
    preview: PreviewMatch,
}

pub fn transcript_results(preview: PreviewMatch) -> TranscriptResults {
    TranscriptResults { dialog: div().relative(), preview }
}

impl ParentElement for TranscriptResults {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.dialog.extend(children);
    }
}

impl RenderOnce for TranscriptResults {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = look::colors(cx);
        let list = matches(window, cx).w(relative(0.35)).flex_none();
        let exchange = v_flex()
            .min_w_0()
            .flex_1()
            .bg(colors.inset)
            .p(Space::XLarge)
            .gap(Space::Large)
            .child(self.preview.header(window, cx))
            .child(self.preview.exchange(window, cx));
        // The crop leaves 16 points on either side. Results start just inside the edge, below the search and summary.
        let inset = Space::Large.size() + look::EDGE;
        let results = h_flex()
            .absolute()
            .left(inset)
            .right(inset)
            .top(px(110.0))
            .items_stretch()
            .text_color(colors.text)
            .typeset(Type::Body, window)
            .child(list)
            .child(exchange);
        self.dialog.child(results)
    }
}

impl PreviewMatch {
    fn header(self, window: &Window, cx: &App) -> Div {
        let source = format!("roundhouse  /  cottonwood-2  /  {}", SELECTED.branch);
        let labels = v_flex()
            .min_w_0()
            .flex_1()
            .gap(Space::XSmall)
            .child(detail(window, cx).truncate().child(source))
            .child(div().truncate().typeset(Type::Heading, window).child(SELECTED.title));
        let position = match self {
            Self::Newest => 1,
            Self::Older => 2,
        };
        let step = |id: &'static str, icon| look::icon_button(id, ButtonKind::Quiet, ControlSize::Small, icon);
        h_flex()
            .gap(Space::Small)
            .child(labels)
            .child(detail(window, cx).child(format!("{position} of {}", SELECTED.count)))
            .child(step("prev-match", Lucide::ChevronUp))
            .child(step("next-match", Lucide::ChevronDown))
    }

    fn exchange(self, window: &Window, cx: &App) -> Div {
        let (prompt, reply, age_ms) = match self {
            Self::Newest => (
                "Does the selection survive a refresh now?",
                "I kept the selection by file path and restored the scroll position after the sidebar refreshes.",
                SELECTED.age_ms,
            ),
            Self::Older => (
                "The sidebar scrolls to the top every time a file changes. Can we keep the selected file in view?",
                "I’ll check what happens when the list reloads.",
                3 * DAY_MS + 9 * HOUR_MS + 40 * MINUTE_MS,
            ),
        };
        let now = look::now_ms(cx);
        let at_ms = now - age_ms;
        let message = |name: &str, words: &'static str, body: Div, hit: bool| {
            let (label, text) = if hit {
                let age = look::ago(at_ms, now);
                let time = look::day_and_time(at_ms, cx).map_or_else(String::new, |when| format!("   ·   {when}"));
                let style = HighlightStyle { background_color: Some(look::colors(cx).found()), ..Default::default() };
                let hits = words.match_indices("sidebar").map(|(i, word)| (i..i + word.len(), style));
                (format!("{name}   ·   {age}{time}"), StyledText::new(words).with_highlights(hits))
            } else {
                (name.to_owned(), StyledText::new(words))
            };
            v_flex().gap(Space::Small).child(detail(window, cx).child(label)).child(body.child(text))
        };
        let bubble = div().p(Space::Medium).corners(Corner::Card).bg(look::colors(cx).prompt);
        let matched_reply = matches!(self, Self::Newest);
        v_flex().gap(Space::Large).child(message("You", prompt, bubble, !matched_reply)).child(message(
            "Agent",
            reply,
            div(),
            matched_reply,
        ))
    }
}
