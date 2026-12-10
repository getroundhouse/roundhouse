use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Anchor, AnyElement, App, IntoElement, ParentElement as _, StyleRefinement, Styled as _, Window, div};
use look::{HoverCard, Region, Typeset as _};

/// The trigger is laid out by `style`, so it can still be cut short. A card with a button in it is a
/// `look::hover_card_with_a_button`, which waits for the pointer to cross to it.
pub(crate) fn on_hover(
    hover: HoverCard,
    trigger: impl IntoElement,
    anchor: Anchor,
    style: StyleRefinement,
    card: impl FnOnce(&Window, &mut App) -> AnyElement + 'static,
) -> HoverCard {
    hover.anchor(anchor).trigger_style(style).trigger(trigger).content(move |_, window, cx| card(window, cx))
}

pub(crate) fn card(
    region: Region,
    heading: Option<String>,
    says: Vec<String>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let card = surface(region).when_some(heading, |card, heading| card.heading(look::card_heading(heading)));
    says.into_iter()
        .fold(card, |card, said| {
            card.under_heading(div().typeset(look::Type::Detail, window).text_color(colors.text_muted).child(said))
        })
        .into_any_element()
}

fn surface(region: Region) -> look::Card {
    look::card(look::CardKind::Over, look::CardWidth::Small).region(region)
}
