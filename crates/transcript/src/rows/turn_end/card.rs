//! A turn's card says only what the turn's end recorded, so a part it doesn't say is left out, and it leaves out the
//! subagents' tokens.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::Region;
use protocol::event::TokenUsage;
use protocol::model::{ModelName, PromptCache};

use super::words::{self, Moment};

pub(super) struct TurnCard {
    pub(super) agent: Option<SharedString>,
    pub(super) models: Vec<ModelName>,
    /// By the hub's clock. `None` where the turn's end doesn't say, as one recorded before the hub added it doesn't.
    pub(super) started_at_ms: Option<i64>,
    pub(super) ended_at_ms: i64,
    pub(super) took: Option<String>,
    pub(super) tokens: Option<TokenUsage>,
    pub(super) cache: Option<PromptCache>,
}

impl TurnCard {
    pub(super) fn card(&self, window: &Window, cx: &App) -> AnyElement {
        let heading = words::heading(&self.models, self.agent.as_deref());
        let times = Moment::at(self.ended_at_ms, cx).map(|ended| {
            let started = self.started_at_ms.and_then(|at_ms| Moment::at(at_ms, cx));
            words::times(started.as_ref(), &ended, self.took.clone())
        });
        let day = times.as_ref().and_then(|times| times.day.clone());
        let times = times.map(|times| table(times.rows, cx));
        let counts = self.tokens.map(|tokens| table(counts(tokens), cx));
        let cache = self.cache.as_ref().and_then(|cache| super::cache::in_the_card(cache, window, cx));
        let card = look::card(look::CardKind::Over, look::CardWidth::Content).region(Region::TurnCard);
        let card = match heading {
            Some(heading) => card.heading(look::card_heading(heading)),
            None => card,
        };
        let card = match day {
            Some(day) => {
                card.under_heading(div().whitespace_nowrap().text_color(look::colors(cx).text_muted).child(day))
            }
            None => card,
        };
        [times, counts, cache].into_iter().flatten().fold(card, |card, part| card.rule().child(part)).into_any_element()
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
    v_flex().gap(look::Space::XSmall).children(rows.into_iter().map(|(name, said)| row(name, said, None, cx)))
}

/// Said together to assistive apps.
pub(super) fn row(name: &'static str, said: String, mark: Option<AnyElement>, cx: &App) -> impl IntoElement {
    h_flex()
        .id(name)
        .justify_between()
        .gap(look::Space::XLarge)
        .aria_label(format!("{name} {said}"))
        .child(div().text_color(look::colors(cx).text_muted).child(name))
        .child(h_flex().gap(look::Space::Small).children(mark).child(div().whitespace_nowrap().child(said)))
        .test_support()
}
