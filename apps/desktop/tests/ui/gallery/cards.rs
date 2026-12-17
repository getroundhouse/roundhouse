#![cfg(test)]

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, PlatformTextSystem, Render,
    Styled as _, TestSupportExt as _, Window, div, px, size,
};
use look::{ButtonKind, CardKind, CardWidth, ControlSize, Type, Typeset as _};

use super::capture::Picture;
use super::headless;
use super::places::{self, Places};

/// In `docs/spec/screens/`.
pub(crate) const NAME: &str = "card-kinds";
const KIND: &str = "look::CardKind";
const WIDTH: &str = "look::CardWidth";
const COLUMN: f32 = 520.0;
const MARGIN: f32 = 32.0;
const BETWEEN: f32 = 48.0;

fn muted(words: &'static str, cx: &App) -> AnyElement {
    div().text_color(look::colors(cx).text_muted).child(words).into_any_element()
}

fn detail(words: &'static str, window: &Window, cx: &App) -> AnyElement {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(words).into_any_element()
}

fn answer(id: &'static str, kind: ButtonKind, size: ControlSize, words: &'static str) -> look::Button {
    look::button(id, kind, size, words)
}

fn of_kind(kind: CardKind, window: &Window, cx: &App) -> look::Card {
    match kind {
        CardKind::Over => look::card(kind, CardWidth::Small)
            .heading(look::card_heading("plum"))
            .under_heading(detail("Built from ~/dev/roundhouse/plum", window, cx))
            .under_heading(detail("Its hub keeps its data in .context/dev", window, cx)),
        CardKind::InPlace => look::card(kind, CardWidth::Fills)
            .heading(look::card_heading("plum"))
            .under_heading(detail("Check the split diff with both sidebars open.", window, cx)),
        CardKind::SidebarStatus => look::card(kind, CardWidth::Fills)
            .heading(look::card_heading("Update ready"))
            .under_heading(detail("Roundhouse 1.0.1", window, cx))
            .child(answer("restart", ButtonKind::Main, ControlSize::Regular, "Restart to update").full_width()),
        CardKind::Inset => look::card(kind, CardWidth::Fills)
            .roomy()
            .heading(look::card_heading("Finish signing in with ChatGPT"))
            .child(h_flex().justify_end().child(answer(
                "cancel-sign-in",
                ButtonKind::Outlined,
                ControlSize::Regular,
                "Cancel",
            ))),
        CardKind::Chat => look::card(kind, CardWidth::Fills)
            .under_heading(
                div()
                    .typeset(Type::Detail, window)
                    .text_color(look::colors(cx).text_faint)
                    .child("What the agent carries on from"),
            )
            .under_heading(muted("The sidebar reads each workspace's pull request from the hub's notice.", cx)),
        CardKind::NeedsYou => look::card(kind, CardWidth::Fills)
            .heading(look::card_heading("Plan").mark(IconName::NotebookPen).end("Waiting for you"))
            .child(div().child("Show each workspace's pull request in the sidebar, from the hub."))
            .child(
                h_flex()
                    .gap(look::Space::Small)
                    .child(answer("approve", ButtonKind::Main, ControlSize::Large, "Approve plan"))
                    .child(answer("keep-planning", ButtonKind::Edged, ControlSize::Large, "Keep planning")),
            ),
        CardKind::Stopped => look::card(kind, CardWidth::Fills)
            .heading(
                look::card_heading("Usage limit reached")
                    .mark(IconName::CircleX)
                    .after(look::badge(look::BadgeKind::Failure, "Twice"))
                    .end("Resets 5:00 PM"),
            )
            .child(muted("You've reached your usage limit. Switch to another model to continue.", cx))
            .child(h_flex().child(answer("retry", ButtonKind::Edged, ControlSize::Large, "Retry"))),
    }
}

fn of_width(width: CardWidth, window: &Window, cx: &App) -> look::Card {
    let said = match width {
        CardWidth::Content => "As wide as what it holds, such as a turn's card.",
        CardWidth::Small => "A few lines, such as a hover card or the context's card.",
        CardWidth::Regular => "More, or what takes a whole line, such as the workspace's card.",
        CardWidth::Fills => "As wide as what it's set in, such as the chat's column.",
    };
    let [name, _] = width.written();
    let heading = look::card_heading(name);
    // A regular one shows a control at its heading's end, as an issue's card has the button that opens its menu.
    let heading = match width {
        CardWidth::Regular => heading.control(
            look::icon_button("card-more", ButtonKind::Faint, ControlSize::Small, IconName::Ellipsis).tooltip("More"),
        ),
        CardWidth::Content | CardWidth::Small | CardWidth::Fills => heading,
    };
    look::card(CardKind::Over, width).heading(heading).under_heading(detail(said, window, cx))
}

fn named(kind: &str, name: &str, sample: impl IntoElement, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    v_flex()
        .gap(look::Space::Small)
        .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(name.to_string()))
        .child(div().id(places::id(kind, name)).test_support().child(sample))
        .into_any_element()
}

struct Sheet;

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx);
        let kind = |kind: CardKind, cx: &App| named(KIND, &kind.written()[0], of_kind(kind, window, cx), window, cx);
        // In a line, so one as wide as what it holds isn't stretched to the column, as it isn't where it opens.
        let width = |width: CardWidth, cx: &App| {
            named(WIDTH, &width.written()[0], h_flex().child(of_width(width, window, cx)), window, cx)
        };
        let column = |width: f32| v_flex().flex_none().w(px(width)).gap(px(BETWEEN / 2.0));
        h_flex()
            .size_full()
            .items_start()
            .gap(px(BETWEEN))
            .p(px(MARGIN))
            .bg(colors.pane)
            .text_color(colors.text)
            .child(
                column(300.0)
                    .child(kind(CardKind::Over, cx))
                    .child(kind(CardKind::InPlace, cx))
                    .child(kind(CardKind::SidebarStatus, cx))
                    .child(kind(CardKind::Inset, cx)),
            )
            .child(
                column(COLUMN)
                    .child(kind(CardKind::Chat, cx))
                    .child(kind(CardKind::NeedsYou, cx))
                    .child(kind(CardKind::Stopped, cx)),
            )
            .child(
                column(COLUMN)
                    .child(width(CardWidth::Content, cx))
                    .child(width(CardWidth::Small, cx))
                    .child(width(CardWidth::Regular, cx))
                    .child(width(CardWidth::Fills, cx)),
            )
    }
}

/// At the app's scale, as the screens are.
pub(crate) fn draw(text_system: &Arc<dyn PlatformTextSystem>) -> (Picture, Places) {
    let mut cx = headless::app(text_system);
    let kinds: Vec<String> = CardKind::ALL.iter().map(|each| each.written()[0].clone()).collect();
    let widths: Vec<String> = CardWidth::ALL.iter().map(|each| each.written()[0].clone()).collect();
    let size = size(px(MARGIN * 2.0 + 300.0 + COLUMN * 2.0 + BETWEEN * 2.0), px(648.0));
    headless::draw_and_measure(
        &mut cx,
        size,
        None,
        |_| Sheet,
        |window| Places::of(window, &[(KIND, &kinds), (WIDTH, &widths)]),
    )
}
