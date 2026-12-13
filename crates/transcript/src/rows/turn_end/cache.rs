//! `docs/spec/chats.md` has the rules for what the newest turn's line and card say of the cache.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Div, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    Window, div,
};
use look::{CacheMark, Typeset as _};
use protocol::model::{CacheState, CacheTtl, PromptCache};

use super::card;
use crate::transcript::IdleCache;

/// Nothing while it's warm, so most lines say nothing of it. It's in muted text's colour, a step brighter than the
/// line, so a wedge of a quarter or less still shows.
pub(super) fn on_the_line(cache: &IdleCache, cx: &App) -> Option<impl IntoElement + use<>> {
    let now_ms = look::now_ms(cx);
    let (mark, said) = match cache.cache.state(now_ms).filter(|_| cache.worth_telling)? {
        CacheState::Warm { .. } => return None,
        CacheState::Expiring { left_ms } => {
            (CacheMark::Left(cache.cache.share_left(now_ms)?), look::expires_in(left_ms))
        }
        CacheState::Expired { .. } => (CacheMark::Clock, "Cache expired".to_string()),
    };
    // Centred on the line without making it taller, as the copy button is.
    let mark = look::cache_mark(mark, look::colors(cx).text_muted);
    Some(div().id("cache").flex().items_center().h_0().aria_label(said).child(mark))
}

/// `None` for a TTL this build doesn't know.
pub(super) fn in_the_card(cache: &PromptCache, window: &Window, cx: &App) -> Option<Div> {
    let now_ms = look::now_ms(cx);
    let (state, expires_at_ms) = (cache.state(now_ms)?, cache.expires_at_ms()?);
    let (mark, left, when) = match state {
        CacheState::Warm { left_ms } | CacheState::Expiring { left_ms } => {
            (CacheMark::Left(cache.share_left(now_ms)?), format!("{} left", look::minutes_left(left_ms)), "Expires at")
        }
        CacheState::Expired { .. } => (CacheMark::Clock, "Expired".to_string(), "Expired at"),
    };
    let muted = look::colors(cx).text_muted;
    let when = look::day_and_time(expires_at_ms, cx).map(|at| format!("{when} {at}"));
    let left = card::row(0, "Cache", left, Some(look::cache_mark(mark, muted).into_any_element()), cx);
    let lasts = h_flex()
        .justify_between()
        .gap(look::Space::XLarge)
        .typeset(look::Type::Detail, window)
        .text_color(muted)
        .children(when)
        .child(div().whitespace_nowrap().child(format!("{} cache", ttl_words(cache.ttl)?)));
    Some(v_flex().gap(look::Space::XSmall).child(left).child(lasts))
}

fn ttl_words(ttl: CacheTtl) -> Option<&'static str> {
    match ttl {
        CacheTtl::FiveMinutes => Some("5m"),
        CacheTtl::OneHour => Some("1h"),
        CacheTtl::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ttl_says_how_long_it_lasts_and_one_this_build_doesnt_know_says_nothing() {
        assert_eq!(ttl_words(CacheTtl::OneHour), Some("1h"));
        assert_eq!(ttl_words(CacheTtl::FiveMinutes), Some("5m"));
        assert_eq!(ttl_words(CacheTtl::Unknown), None);
    }
}
