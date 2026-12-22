use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled as _, TestSupportExt as _, Window, div,
};

use super::{CardKind, CardWidth};
use crate::baseline::LineText;
use crate::colors::colors;
use crate::icon_sizes::{IconSize, IconSizing as _};
use crate::over::shadow;
use crate::region::Region;
use crate::shape::{Corner, EDGE, Shaped as _};
use crate::space::Space;
use crate::typography::{Type, Typeset as _};

pub fn card(kind: CardKind, width: CardWidth) -> Card {
    Card { kind, width, spacing: Spacing::Regular, heading: None, under: Vec::new(), parts: Vec::new(), id: None }
}

/// A full-width inset with more room at the sides for the chat's requests and failures.
pub fn transcript_card() -> Card {
    Card { spacing: Spacing::Transcript, ..card(CardKind::Inset, CardWidth::Fills) }
}

pub fn card_heading(words: impl Into<SharedString>) -> CardHeading {
    CardHeading { words: words.into(), mark: None, after: Vec::new(), end: None, control: None }
}

enum Spacing {
    Regular,
    Roomy,
    Transcript,
}

enum Part {
    Element(AnyElement),
    Rule,
}

enum Known {
    Region(Region),
    Id(ElementId),
}

#[derive(IntoElement)]
#[must_use]
pub struct Card {
    kind: CardKind,
    width: CardWidth,
    spacing: Spacing,
    heading: Option<CardHeading>,
    under: Vec<AnyElement>,
    parts: Vec<Part>,
    id: Option<Known>,
}

impl Card {
    pub fn heading(mut self, heading: CardHeading) -> Self {
        self.heading = Some(heading);
        self
    }

    /// Something said under its heading, as part of it, such as the day a turn ended.
    pub fn under_heading(mut self, element: impl IntoElement) -> Self {
        self.under.push(element.into_any_element());
        self
    }

    /// Adds a rule, as far from the parts on either side as they are from each other.
    pub fn rule(mut self) -> Self {
        self.parts.push(Part::Rule);
        self
    }

    pub fn region(mut self, region: Region) -> Self {
        self.id = Some(Known::Region(region));
        self
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(Known::Id(id.into()));
        self
    }

    /// Gives the card more room around and between its parts, as a dialog has, for a form set in place, such as a panel
    /// in Settings.
    pub fn roomy(mut self) -> Self {
        self.spacing = Spacing::Roomy;
        self
    }
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.parts.extend(elements.into_iter().map(Part::Element));
    }
}

impl RenderOnce for Card {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = colors(cx);
        let surfaces = crate::surfaces(cx);
        let kind = self.kind;
        let (sides, ends, between) = match self.spacing {
            Spacing::Regular => (Space::Medium, Space::Medium, Space::Medium),
            Spacing::Roomy => (Space::XLarge, Space::XLarge, Space::Large),
            Spacing::Transcript => (Space::Large, Space::Medium, Space::Medium),
        };
        let heading = self.heading.map(|heading| heading.drawn(kind, window, cx));
        let top = (heading.is_some() || !self.under.is_empty())
            .then(|| v_flex().gap(Space::XSmall).children(heading).children(self.under).into_any_element());
        let drawn = v_flex()
            .flex_none()
            .when_some(self.width.width(), gpui_kit::Styled::w)
            .when(self.width == CardWidth::Fills, gpui_kit::Styled::w_full)
            .px(sides)
            .py(ends)
            .gap(between)
            .corners(Corner::Card)
            .bg(kind.surface(colors, surfaces))
            .when_some(kind.edge(colors, surfaces), |card, edge| card.border(EDGE).border_color(edge))
            .when(kind.casts_a_shadow(), |card| card.shadow(shadow(colors)))
            .typeset(Type::Body, window)
            .text_color(colors.text)
            .children(top)
            .children(self.parts.into_iter().map(|part| match part {
                Part::Element(element) => element,
                Part::Rule => div().flex_none().h(EDGE).bg(kind.line(colors)).into_any_element(),
            }));
        match self.id {
            Some(Known::Region(region)) => drawn.id(region.id()).test_support().into_any_element(),
            Some(Known::Id(id)) => drawn.id(id).test_support().into_any_element(),
            None => drawn.into_any_element(),
        }
    }
}

#[must_use]
pub struct CardHeading {
    words: SharedString,
    mark: Option<IconName>,
    after: Vec<AnyElement>,
    end: Option<SharedString>,
    control: Option<AnyElement>,
}

impl CardHeading {
    pub fn mark(mut self, icon: IconName) -> Self {
        self.mark = Some(icon);
        self
    }

    pub fn after(mut self, element: impl IntoElement) -> Self {
        self.after.push(element.into_any_element());
        self
    }

    pub fn end(mut self, words: impl Into<SharedString>) -> Self {
        self.end = Some(words.into());
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    fn drawn(self, kind: CardKind, window: &Window, cx: &App) -> AnyElement {
        let colors = colors(cx);
        let tint = kind.tint(colors);
        let mark = self.mark.map(|mark| {
            Icon::new(mark).flex_none().sized(IconSize::Large, window).text_color(tint.unwrap_or(colors.text_muted))
        });
        let line_text = (!self.after.is_empty() || self.end.is_some()).then(|| LineText::new(window, cx));
        let ends = self.end.is_some();
        let words = div().min_w_0().emphasis().text_color(tint.unwrap_or(colors.text)).child(self.words);
        let words = match &line_text {
            Some(line_text) => line_text.body.set(words),
            None => words,
        };
        let end = self.end.zip(line_text.as_ref()).map(|(end, line_text)| {
            line_text.detail.set(div().ml_auto().flex_none().text_color(colors.text_faint).child(end))
        });
        h_flex()
            .gap(Space::Small)
            .children(mark)
            .child(words)
            .children(self.after)
            .children(end)
            // In a box no taller than nothing, centred on the line, so a control taller than the heading's words
            // reaches into the room around it rather than making the heading taller.
            .children(self.control.map(|control| {
                div().when(!ends, gpui_kit::Styled::ml_auto).flex_none().h_0().flex().items_center().child(control)
            }))
            .into_any_element()
    }
}
