use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{IconSizing as _, Lined as _, Shaped as _, Typeset as _};

pub fn default_badge() -> look::Badge {
    look::badge(look::BadgeKind::Plain, "Default")
}

/// About as tall as the name's line.
const PICTURE: Pixels = px(24.0);

#[derive(Clone, Copy)]
pub struct Columns {
    pub how: Pixels,
    /// Kept even where there's nothing to say, so the menus line up.
    pub detail: Pixels,
}

impl Columns {
    /// Share the space before the status equally between the name (including its icon) and the host.
    pub fn balanced(width: Pixels, detail: Pixels, window: &Window) -> Self {
        let how = (width - menu_space(window) - detail) / 2.0 - look::Space::Medium.size();
        Self { how, detail }
    }
}

#[derive(Clone, Copy)]
pub enum Marker {
    Default,
    Draft,
}

impl Marker {
    fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Draft => "Draft",
        }
    }

    fn draw(self, id: &SharedString, window: &Window, cx: &App) -> AnyElement {
        match self {
            Self::Default => default_badge_of(id).into_any_element(),
            Self::Draft => div()
                .id(SharedString::from(format!("{id}-draft")))
                .flex_none()
                .role(Role::Label)
                .aria_label(self.label())
                .typeset(look::Type::Detail, window)
                .text_color(look::colors(cx).text_muted)
                .child("· Draft")
                .test_support()
                .into_any_element(),
        }
    }
}

pub struct Row {
    /// An ID for tests to find it by, and the start of its parts' IDs.
    pub id: SharedString,
    pub picture: Picture,
    pub name: String,
    pub dim: bool,
    pub marker: Option<Marker>,
    pub how: Option<SharedString>,
    pub detail: Option<Detail>,
    pub menu: Option<AnyElement>,
    pub card: Option<Card>,
    pub under: Vec<AnyElement>,
}

pub struct Card {
    /// Assistive apps are told it as what the line is, whether or not it shows.
    pub said: String,
    pub shown: Shown,
}

/// Draws the card in the window it opens in.
pub type Shown = Box<dyn FnOnce(&Window, &App) -> AnyElement>;

pub enum Picture {
    /// The name's first letter, as for a GitHub account, since the app fetches nothing from GitHub.
    Initial(char),
    Nobody,
    Mark(Lucide),
    Artwork(Box<Div>),
}

impl Picture {
    pub fn of(name: &str) -> Picture {
        name.chars().next().map_or(Picture::Nobody, |first| Picture::Initial(first.to_ascii_uppercase()))
    }
}

pub enum Detail {
    Said(String, Tone),
    /// Keep this status beside the name even when the host moves beneath it.
    Beside(String, Tone),
    /// A status with its own hit target stays beside the name at both widths.
    Control(AnyElement),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    /// For what isn't wrong yet, or may right itself.
    Warning,
    /// For what has to be put right.
    Problem,
}

fn menu_space(window: &Window) -> Pixels {
    look::Space::Large.size() + look::ControlSize::Small.height(window)
}

pub fn headings(
    labels: [&'static str; 3],
    columns: Option<Columns>,
    empty: bool,
    window: &Window,
    cx: &App,
) -> Option<Div> {
    let columns = columns.filter(|_| !empty)?;
    let text =
        |s: &'static str| div().typeset(look::Type::Detail, window).text_color(look::colors(cx).text_muted).child(s);
    Some(
        h_flex()
            .gap(look::Space::Medium)
            .pb(look::Space::Medium)
            .pr(menu_space(window))
            .child(text(labels[0]).flex_1())
            .child(text(labels[1]).w(columns.how))
            .child(text(labels[2]).w(columns.detail)),
    )
}

pub fn record(row: Row, columns: Option<Columns>, selected: bool, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    // What the line is, to assistive apps, when it has a card, which they're told of as it takes the focus.
    let label =
        [Some(row.name.clone()), row.marker.map(|m| m.label().to_string()), row.how.as_ref().map(ToString::to_string)];
    let label = label.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let named = div().truncate().emphasis().text_color(if row.dim { colors.text_muted } else { colors.text });
    let name = h_flex()
        .flex_1()
        .min_w_0()
        .gap(look::Space::Small)
        .child(named.child(row.name))
        .children(row.marker.map(|m| m.draw(&row.id, window, cx)));
    let control = matches!(row.detail, Some(Detail::Control(_)));
    let beside = control || matches!(row.detail, Some(Detail::Beside(..)));
    let detail = row.detail.map(|detail| match detail {
        Detail::Control(control) => control,
        Detail::Said(said, tone) | Detail::Beside(said, tone) => {
            said_as(&row.id, said, tone, window, cx).into_any_element()
        }
    });
    let cells = h_flex().flex_1().min_w_0().gap(look::Space::Medium).child(picture(row.picture, window, cx));
    let said = if let Some(columns) = columns {
        // The button's padding and focus ring can extend into the gap between columns.
        let status = if control { h_flex().flex_none().w(columns.detail) } else { column(columns.detail, window, cx) };
        cells
            .h(look::RowSize::Large.height(window) - look::EDGE)
            .child(name)
            .child(column(columns.how, window, cx).children(row.how))
            .child(status.children(detail))
    } else {
        let notes = v_flex()
            .flex_1()
            .min_w_0()
            .gap(look::Space::XSmall)
            .typeset(look::Type::Detail, window)
            .text_color(colors.text_muted)
            .child(name.typeset(look::Type::Body, window))
            .children(row.how.map(|how| div().truncate().child(how)));
        let cells = cells.py(look::Space::Medium);
        if beside {
            cells.child(notes).child(div().typeset(look::Type::Detail, window).children(detail))
        } else {
            cells.child(notes.children(detail))
        }
    };
    let said = match row.card {
        Some(card) => with_card(&row.id, said, label, card),
        None => said.into_any_element(),
    };
    let line = h_flex()
        .items_center()
        .child(said)
        .child(h_flex().flex_none().w(menu_space(window)).justify_end().children(row.menu));
    let line = if selected { line.bg(colors.inset) } else { line };
    v_flex().id(row.id).line_under(cx).child(line).children(row.under).test_support().into_any_element()
}

fn with_card(id: &SharedString, said: Div, label: String, card: Card) -> AnyElement {
    look::hover_card(SharedString::from(format!("{id}-card")))
        .anchor(Anchor::TopLeft)
        .trigger_style(StyleRefinement::default().flex_1().min_w_0())
        .on_focus(Role::Group, label, card.said)
        .trigger(said)
        .content(move |_, window, cx| (card.shown)(window, cx))
        .into_any_element()
}

fn default_badge_of(id: &SharedString) -> look::Badge {
    default_badge().id(SharedString::from(format!("{id}-default")))
}

fn column(width: Pixels, window: &Window, cx: &App) -> Div {
    div()
        .flex_none()
        .w(width)
        .min_w_0()
        .truncate()
        .typeset(look::Type::Body, window)
        .text_color(look::colors(cx).text_muted)
}

/// Said in words too, as one label, for assistive apps, which can't see the colour.
fn said_as(id: &SharedString, said: String, tone: Tone, window: &Window, cx: &App) -> impl IntoElement + use<> {
    let colors = look::colors(cx);
    let color = match tone {
        Tone::Plain => colors.text_muted,
        Tone::Warning => colors.warning,
        Tone::Problem => colors.error,
    };
    let warns = matches!(tone, Tone::Warning | Tone::Problem);
    let sign = warns.then(|| Icon::new(Lucide::TriangleAlert).sized(look::IconSize::Regular, window).flex_none());
    h_flex()
        .id(SharedString::from(format!("{id}-says")))
        .role(Role::Label)
        .aria_label(said.clone())
        .gap(look::Space::Small)
        .text_color(color)
        .children(sign)
        .child(div().min_w_0().truncate().child(said))
        .test_support()
}

fn picture(picture: Picture, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let tile = div().flex_none().size(PICTURE).flex().items_center().justify_center();
    match picture {
        Picture::Initial(initial) => {
            tile.rounded_full().bg(colors.control_edge).emphasis().text_color(colors.text).child(initial.to_string())
        }
        Picture::Nobody => tile.rounded_full().border(look::EDGE).border_color(colors.control_edge),
        Picture::Artwork(mark) => *mark,
        Picture::Mark(icon) => tile
            .corners(look::Corner::Control)
            .bg(colors.control_edge)
            .child(Icon::new(icon).sized(look::IconSize::Large, window).text_color(colors.text_muted)),
    }
}

pub fn failed_line(id: &SharedString, said: &str, window: &Window, cx: &App) -> AnyElement {
    let line = div().id(SharedString::from(format!("{id}-failed"))).role(Role::Alert).aria_label(said.to_string());
    line.pb(look::Space::Medium)
        .typeset(look::Type::Body, window)
        .text_color(look::colors(cx).error)
        .child(said.to_string())
        .test_support()
        .into_any_element()
}

/// Opens towards the left, so it stays inside the page's column.
pub fn menu(
    id: SharedString,
    name: &str,
    off: bool,
    items: impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static,
) -> AnyElement {
    look::icon_button(id, look::ButtonKind::Borderless, look::ControlSize::Small, IconName::Ellipsis)
        .accessibility_label(format!("More for {name}"))
        .off(off)
        .menu(Anchor::TopRight, items)
        .into_any_element()
}
