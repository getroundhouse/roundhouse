//! Each card says only what it's been told, so a part nobody has said is left out.

use client_ui::usage_card::{UsageBalance, UsageGroup, UsageLimit};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement, SharedString, Styled,
    TestSupportExt as _, WeakEntity, Window, div, px, relative,
};
use look::{HoldOpen, Region, Typeset as _};
use protocol::model::{AskingToCompact, ContextPart, ContextPartKind, ContextUsage};

use super::usage::Chosen;
use super::{Usage, moving, words};
use crate::limits::{InAChat, Shown};
use crate::workspace_pane::WorkspacePane;

pub(super) fn surface(region: Region) -> look::Card {
    look::card(look::CardKind::Over, look::CardWidth::Small).region(region)
}

fn under_a_rule(card: look::Card, part: Option<impl IntoElement>) -> look::Card {
    match part {
        Some(part) => card.rule().child(part),
        None => card,
    }
}

/// `usage` is given only when the bars aren't drawn, since this is then the one card there is to say whose account it
/// is, and to move the chat to another, which `hold` keeps the card open for.
pub(super) fn context_card(
    context: &ContextUsage,
    usage: Option<&Usage>,
    hold: &HoldOpen,
    compacts: Option<&Compacts>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let whose = usage.and_then(|usage| whose(usage, Plan::WithWhose, hold, window, cx));
    let compact = compacts.map(|compacts| compact(compacts, window, cx));
    let card = under_a_rule(surface(Region::ContextCard).child(room(context, window, cx)), compact);
    under_a_rule(card, whose).into_any_element()
}

/// A chat whose agent compacts when asked.
pub(super) struct Compacts {
    pub(super) pane: WeakEntity<WorkspacePane>,
    /// `None` with no hub to ask, and until it has said.
    pub(super) asking: Option<AskingToCompact>,
}

fn compact(Compacts { pane, asking }: &Compacts, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let pane = pane.clone();
    // Mid-turn the hub queues it, so it says the same then.
    let off = !matches!(asking, Some(AskingToCompact::Now | AskingToCompact::AfterTheTurn));
    let button = look::button("context-compact", look::ButtonKind::Outlined, look::ControlSize::Small, "Compact")
        .off(off)
        .on_click(move |_, _, cx| {
            let _ = pane.update(cx, WorkspacePane::compact);
        });
    let said = div()
        .min_w_0()
        .truncate()
        .typeset(look::Type::Detail, window)
        .text_color(colors.text_faint)
        .child("Summarize to make room");
    h_flex().justify_between().items_center().gap(look::Space::Medium).child(said).child(button)
}

/// `hold` keeps the card open for the menu that moves the chat to another account.
pub(super) fn usage_card(
    usage: &Usage,
    called: SharedString,
    hold: &HoldOpen,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let group = |heading: &Option<SharedString>, limits: &[Shown]| {
        let limit = |shown: &Shown| {
            let reserve = crate::limits::reserve_for(&usage.account, &shown.limit);
            UsageLimit {
                name: shown.name.clone(),
                left_percent: shown.left_percent,
                under: crate::limits::under_in_a_card(shown, reserve, cx),
                reserve,
                said: crate::limits::said_in_a_card(shown, heading.as_deref(), reserve, cx).into(),
            }
        };
        UsageGroup { heading: heading.clone(), limits: limits.iter().map(limit).collect() }
    };
    let InAChat { watched, under, others, balances } = &usage.limits;
    let balance = |(name, left): &(SharedString, SharedString)| UsageBalance { name: name.clone(), left: left.clone() };
    let limits = client_ui::usage_card::Usage {
        heading: called,
        plan: usage.records.account_identity(&usage.account).plan.map(SharedString::from),
        watched: group(under, watched),
        others: others.iter().map(|(heading, limits)| group(heading, limits)).collect(),
        balances: balances.iter().map(balance).collect(),
    };
    let whose = whose(usage, Plan::BesideHeading, hold, window, cx);
    client_ui::usage_card::usage_card(limits, whose, window, cx).into_any_element()
}

/// The room the agent keeps back is split off the bar's end.
fn room(context: &ContextUsage, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let kept_back = context.tokens_of(ContextPartKind::Buffer);
    let left = words::room_left(room_left(context), kept_back > 0);
    let used = format!("{} used", words::whole_percent(context.used_fraction()));
    let of =
        format!("{}/{}", written_counts::shortened(context.used_tokens), written_counts::shortened(context.max_tokens));
    let under = h_flex()
        .justify_between()
        .gap(look::Space::Medium)
        .typeset(look::Type::Detail, window)
        .child(div().min_w_0().truncate().text_color(colors.text_muted).child(left))
        .child(div().flex_none().text_color(colors.text_faint).child(of));
    let parts: Vec<Div> = in_it(context)
        .into_iter()
        .map(|part| share(part.name.clone(), written_counts::shortened(part.tokens), cx))
        .collect();
    v_flex()
        .gap(look::Space::XSmall)
        .child(heading("Context", Some(used.into()), cx))
        .child(bar_with_room_kept_back(context.used_fraction(), context.fraction(kept_back), cx))
        .child(under)
        .children(words::capped(context).map(|said| {
            div()
                .id("context-capped")
                .typeset(look::Type::Detail, window)
                .text_color(colors.text_faint)
                .child(said)
                .test_support()
        }))
        .children((!parts.is_empty()).then(|| v_flex().mt(look::Space::Small).gap(look::Space::XSmall).children(parts)))
}

/// None, rather than less, for an agent that says it has used more than that.
fn room_left(context: &ContextUsage) -> u64 {
    let taken = context.used_tokens.saturating_add(context.tokens_of(ContextPartKind::Buffer));
    context.max_tokens.saturating_sub(taken)
}

/// Room that's free or kept back isn't in it, and neither is what the agent loads only when it needs it. A part of a
/// kind nobody said is, since it may be.
fn in_it(context: &ContextUsage) -> Vec<&ContextPart> {
    let held = |part: &&ContextPart| match part.kind {
        ContextPartKind::Used | ContextPartKind::Unknown => true,
        ContextPartKind::Deferred | ContextPartKind::Buffer | ContextPartKind::Free => false,
    };
    let mut parts: Vec<&ContextPart> = context.parts.iter().filter(held).collect();
    parts.sort_by_key(|part| std::cmp::Reverse(part.tokens));
    parts
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Plan {
    WithWhose,
    BesideHeading,
}

/// `None` when nothing says any of them.
fn whose(usage: &Usage, plan: Plan, hold: &HoldOpen, window: &Window, cx: &App) -> Option<AnyElement> {
    let colors = look::colors(cx);
    let who = crate::names::account(&usage.records, &usage.account);
    let identity = usage.records.account_identity(&usage.account);
    let plan = identity.plan.filter(|_| plan == Plan::WithWhose);
    let chosen = (usage.chosen == Chosen::Automatically).then(|| "Chosen automatically".to_string());
    let login = identity.login.filter(|_| !usage.in_reserve || who.is_some());
    let how: Vec<String> = [plan, login, identity.model_provider, chosen].into_iter().flatten().collect();
    if !usage.in_reserve && who.is_none() && how.is_empty() && usage.moves.is_none() {
        return None;
    }
    let move_button = usage.moves.as_ref().map(|moves| moving::button(moves, hold));
    let how = (!how.is_empty()).then(|| how.join(" · "));
    let said = if usage.in_reserve {
        let name = crate::names::called(&usage.records, &usage.account);
        client_ui::usage_card::reserved_account(name, how, move_button, window, cx)
    } else {
        // Either can be long, such as an email, so each is cut off rather than wrapped.
        let who = who.map(|who| div().truncate().text_color(colors.text_muted).child(who));
        let how = how
            .map(|how| div().truncate().typeset(look::Type::Detail, window).text_color(colors.text_faint).child(how));
        let said = v_flex()
            .id("account")
            .flex_1()
            .min_w_0()
            .gap(look::Space::XSmall)
            .children(who)
            .children(how)
            .test_support();
        h_flex().items_center().gap(look::Space::Medium).child(said).children(move_button).into_any_element()
    };
    if usage.account.held_login.is_some()
        && usage.account.login_agent.and_then(|kind| usage.records.agents().of(kind)).and_then(|agent| agent.sign_in)
            == Some(protocol::model::AgentSignIn::ChatGpt)
    {
        let plan = client_ui::chatgpt::usage(window, cx);
        return Some(v_flex().gap(look::Space::Small).child(said).child(plan).into_any_element());
    }
    Some(said)
}

fn heading(name: impl Into<SharedString>, comes_to: Option<SharedString>, cx: &App) -> Div {
    let muted = look::colors(cx).text_muted;
    h_flex()
        .justify_between()
        .child(div().emphasis().child(name.into()))
        .children(comes_to.map(|comes_to| div().text_color(muted).child(comes_to)))
}

/// The name is the agent's, so it's the one cut off if they don't both fit.
fn share(name: impl Into<SharedString>, share: String, cx: &App) -> Div {
    let colors = look::colors(cx);
    let muted = colors.text_muted;
    h_flex()
        .justify_between()
        .gap(look::Space::Medium)
        .child(div().min_w_0().truncate().text_color(muted).child(name.into()))
        .child(div().flex_none().text_color(colors.text_faint).child(share))
}

/// The gap is where the agent shrinks the conversation. Both are shares of the whole, from 0 to 1.
fn bar_with_room_kept_back(used: f32, kept_back: f32, cx: &App) -> Div {
    let color = look::colors(cx).text;
    let usable = (1.0 - kept_back).clamp(0.01, 1.0);
    let filled = div().h_full().rounded_full().bg(color).w(relative((used / usable).clamp(0.0, 1.0)));
    let track = || div().h_full().rounded_full().bg(look::Strength::Soft.of(color));
    h_flex()
        .w_full()
        .h(crate::limits::BAR_IN_A_CARD)
        .gap(px(3.0))
        .child(track().w(relative(usable)).flex_shrink(1.0).child(filled))
        .children((kept_back > 0.0).then(|| track().flex_1()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(used_tokens: u64, max_tokens: u64, parts: &[(&str, u64, ContextPartKind)]) -> ContextUsage {
        let parts = parts.iter().map(|&(name, tokens, kind)| ContextPart { name: name.to_string(), tokens, kind });
        ContextUsage { used_tokens, max_tokens, model_tokens: None, max_set_by: None, parts: parts.collect() }
    }

    #[test]
    fn the_room_left_is_what_isnt_used_or_kept_back_and_never_less_than_none() {
        let kept_back = [("Autocompact buffer", 33_000, ContextPartKind::Buffer)];

        assert_eq!(room_left(&context(313_500, 500_000, &kept_back)), 153_500);
        assert_eq!(room_left(&context(313_500, 500_000, &[])), 186_500, "an agent that keeps none back");
        assert_eq!(room_left(&context(480_000, 500_000, &kept_back)), 0, "into the room it keeps back");
        assert_eq!(room_left(&context(600_000, 500_000, &[])), 0);
    }

    #[test]
    fn only_whats_in_the_context_is_listed_largest_first() {
        let context = context(
            0,
            0,
            &[
                ("System prompt", 4_000, ContextPartKind::Used),
                ("System tools (deferred)", 19_500, ContextPartKind::Deferred),
                ("Messages", 298_500, ContextPartKind::Used),
                ("Memory", 900, ContextPartKind::Unknown),
                ("Autocompact buffer", 33_000, ContextPartKind::Buffer),
                ("Free space", 153_500, ContextPartKind::Free),
            ],
        );

        let listed: Vec<&str> = in_it(&context).into_iter().map(|part| part.name.as_str()).collect();

        assert_eq!(listed, ["Messages", "System prompt", "Memory"], "a part of a kind nobody said may be in it");
    }
}
