use std::path::Path;

use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, Context, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString,
    StyleRefinement, Styled, TestSupportExt as _, Window, div,
};
use look::{IconSizing as _, Lined as _, Region, TaskRing, Tooltipped as _, Typeset as _};

use super::{controls, download, update_card};
use crate::app::{AppView, BuildLine};
use crate::checkout::Checkout;
use crate::updates::{Answer, Download, Kind, Said};

/// Whatever it says, so a check for updates never moves the sidebar above it.
const SIZE: look::RowSize = look::RowSize::Small;

enum Pointed {
    /// The words again, in a tooltip, since they're a few.
    Words,
    /// A card, with a heading and what's said under it, such as what went wrong.
    Card { heading: String, says: Vec<String> },
}

/// The icon's slot is as wide as the ring, so the words start in one place whichever it is.
fn in_the_versions_place(
    id: &'static str,
    icon: impl IntoElement,
    words: impl Into<SharedString>,
    pointed: Pointed,
    color: Hsla,
    window: &Window,
) -> AnyElement {
    let words = words.into();
    let line = h_flex()
        .id(id)
        .min_w_0()
        .gap(look::Space::Small)
        .text_color(color)
        .child(h_flex().flex_none().w(look::Size::Inline.width(window)).justify_center().child(icon))
        .child(div().min_w_0().truncate().child(words.clone()));
    match pointed {
        Pointed::Words => line.says(words, window).test_support().into_any_element(),
        Pointed::Card { heading, says } => over_the_line(line.test_support(), Some(heading), says),
    }
}

/// The card is from the line's left edge, so it stays over the sidebar's foot rather than the build line's buttons.
fn over_the_line(line: impl IntoElement, heading: Option<String>, says: Vec<String>) -> AnyElement {
    let style = StyleRefinement::default().min_w_0().overflow_hidden();
    let card =
        move |window: &Window, cx: &mut App| crate::says_more::card(Region::BuildLineCard, heading, says, window, cx);
    crate::says_more::on_hover(look::hover_card("build-line-hover"), line, Anchor::BottomLeft, style, card)
        .into_any_element()
}

/// A download that isn't what the release workflow signed is red, since it may be someone tampering with the update.
fn about_updating(said: Said<'_>, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    match said {
        Said::Checking => {
            let words = "Checking for updates…";
            let ring = look::task_ring(TaskRing::Running, cx);
            in_the_versions_place("checking-for-updates", ring, words, Pointed::Words, colors.text_faint, window)
        }
        Said::Download(Download::Percent(percent)) => download::FanDots(percent).into_any_element(),
        Said::Download(Download::UnknownSize) => {
            let words = if download::compact(cx) { "Downloading…" } else { "Downloading update…" };
            let ring = look::task_ring(TaskRing::Running, cx);
            in_the_versions_place("update-downloading", ring, words, Pointed::Words, colors.text_muted, window)
        }
        Said::Download(Download::Verifying) => {
            let ring = look::task_ring(TaskRing::Running, cx);
            in_the_versions_place(
                "update-verifying",
                ring,
                "Verifying update…",
                Pointed::Words,
                colors.text_muted,
                window,
            )
        }
        Said::Answer(answer) => {
            let icon = match answer {
                Answer::UpToDate => IconName::Check,
                Answer::NotUpdating => IconName::Info,
            };
            let words = answer.text();
            in_the_versions_place(
                "update-answer",
                Icon::new(icon).sized(look::IconSize::Small, window),
                words,
                Pointed::Words,
                colors.text_muted,
                window,
            )
        }
        Said::Problem(problem) => {
            let color = if matches!(problem.kind, Kind::Refused(_)) { colors.error } else { colors.text_muted };
            let (words, icon) =
                (problem.summary(), Icon::new(IconName::TriangleAlert).sized(look::IconSize::Small, window));
            let pointed = Pointed::Card { heading: words.clone(), says: vec![problem.detail.clone()] };
            in_the_versions_place("update-problem", icon, words, pointed, color, window)
        }
    }
}

fn version(line: &BuildLine, cx: &App) -> AnyElement {
    let text = div().id("version").truncate().text_color(look::colors(cx).text_faint);
    let BuildLine { app, other_hub, .. } = line;
    let Some(hub) = other_hub else { return text.child(app.clone()).test_support().into_any_element() };
    let says = vec![
        "The app leaves a hub someone started themselves for them to update, and never restarts a newer one."
            .to_string(),
    ];
    let heading = format!("The hub is {hub}, and this app is {app}");
    over_the_line(text.child(format!("{app} · hub {hub}")).test_support(), Some(heading), says)
}

fn checkout_card(checkout: &Checkout, data_dir: &Path, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let mut says = checkout.note().map(str::to_string).into_iter().collect::<Vec<_>>();
    says.push(format!("Built from {}", checkout.root().display()));
    says.push(format!("Its hub keeps its data in {}", data_dir.display()));
    let heading = checkout.name();
    let note = checkout.note().map(|note| {
        let text =
            div().id("checkout-note").typeset(look::Type::Detail, window).text_color(colors.text_muted).line_clamp(4);
        text.child(note.to_string()).test_support()
    });
    let card = look::card(look::CardKind::InPlace, look::CardWidth::Fills)
        .id("checkout-card")
        .heading(look::card_heading(checkout.name()))
        .when_some(note, look::Card::under_heading);
    let details = move |window: &Window, cx: &mut App| {
        crate::says_more::card(Region::CheckoutDetails, Some(heading), says, window, cx)
    };
    let style = StyleRefinement::default().w_full();
    crate::says_more::on_hover(look::hover_card("checkout-hover"), card, Anchor::BottomLeft, style, details)
        .into_any_element()
}

/// The two buttons are kept apart by their own room, so they read as a pair.
fn build_line(line: &BuildLine, window: &Window, cx: &mut Context<AppView>) -> impl IntoElement {
    let said = crate::updates::said(cx).map_or_else(|| version(line, cx), |said| about_updating(said, window, cx));
    h_flex()
        .id("build-line")
        .w_full()
        .h(SIZE.height(window))
        .pl(look::Space::Small)
        .gap(look::Space::XSmall)
        .typeset(look::Type::Detail, window)
        .child(div().flex_1().min_w_0().child(said))
        .child(h_flex().flex_none().child(controls::help()).child(controls::settings(cx)))
        .test_support()
}

pub(in super::super) fn footer(app: &AppView, window: &Window, cx: &mut Context<AppView>) -> impl IntoElement {
    let build = app.build_line(cx);
    let checkout = app.checkout.as_ref().map(|checkout| checkout_card(checkout, &app.hub.paths.data_dir, window, cx));
    let card = update_card(&build, app.update_question.as_ref(), window, cx);
    v_flex()
        .flex_none()
        .p(look::Space::Small)
        .gap(look::Space::Small)
        .line_over(cx)
        .when_some(checkout, ParentElement::child)
        .when_some(card, ParentElement::child)
        .child(build_line(&build, window, cx))
}
