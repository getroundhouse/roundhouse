//! A turn's card says only what the turn's end recorded, so a part it doesn't say is left out, and it leaves out the
//! subagents' tokens.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::Region;
use protocol::event::{ModelReroute, TokenUsage};
use protocol::model::{ModelName, PromptCache};

use super::words::Times;

pub(crate) struct TurnCard {
    pub(crate) agent: Option<SharedString>,
    pub(crate) models: Vec<ModelName>,
    pub(crate) reroutes: Vec<ModelReroute>,
    pub(crate) tokens: Option<TokenUsage>,
    pub(crate) cache: Option<PromptCache>,
}

impl TurnCard {
    pub(crate) fn card(&self, times: Option<Times>, window: &Window, cx: &App) -> AnyElement {
        let models = super::models::rows(&self.models, &self.reroutes);
        let models = (!models.is_empty()).then(|| table(models, cx));
        let day = times.as_ref().and_then(|times| times.day.clone());
        let times = times.map(|times| table(times.rows, cx));
        let counts = self.tokens.map(|tokens| table(counts(tokens), cx));
        let cache = self.cache.as_ref().and_then(|cache| super::cache::in_the_card(cache, window, cx));
        let card = look::card(look::CardKind::Over, look::CardWidth::Content).region(Region::TurnCard);
        let mut divided = self.agent.is_some() || day.is_some();
        let card = match (&self.agent, day) {
            (Some(name), Some(day)) => card.heading(look::card_heading(name.clone()).end(day)),
            (Some(name), None) => card.heading(look::card_heading(name.clone())),
            (None, Some(day)) => card.heading(look::card_heading(day)),
            (None, None) => card,
        };
        [models, times, counts, cache]
            .into_iter()
            .flatten()
            .fold(card, |card, part| {
                let card = if divided { card.rule() } else { card };
                divided = true;
                card.child(part)
            })
            .into_any_element()
    }
}

/// Counted as the context's card counts.
fn counts(tokens: TokenUsage) -> Vec<(&'static str, String)> {
    let counts = [
        ("Input", tokens.input_tokens),
        ("Output", tokens.output_tokens),
        ("Cache read", tokens.cache_read_tokens),
        ("Cache write", tokens.cache_write_tokens),
    ];
    counts.into_iter().map(|(name, count)| (name, written_counts::shortened(count))).collect()
}

fn table(rows: Vec<(&'static str, String)>, cx: &App) -> Div {
    v_flex()
        .gap(look::Space::XSmall)
        .children(rows.into_iter().enumerate().map(|(index, (name, said))| row(index, name, said, None, cx)))
}

/// Said together to assistive apps.
pub(super) fn row(
    index: usize,
    name: &'static str,
    said: String,
    mark: Option<AnyElement>,
    cx: &App,
) -> impl IntoElement {
    h_flex()
        .id((name, index))
        .justify_between()
        .gap(look::Space::XLarge)
        .aria_label(format!("{name} {said}"))
        .child(div().text_color(look::colors(cx).text_muted).child(name))
        .child(h_flex().gap(look::Space::Small).children(mark).child(div().whitespace_nowrap().child(said)))
        .test_support()
}
